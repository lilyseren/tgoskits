//! Nintendo Old 3DS MCU (I2C Bus 1) and LCD backlight driver.
//!
//! Physical MMIO resources come exclusively from FDT (`compatible = "nintendo,3ds-mcu"`):
//! - `reg[0]`: I2C2 controller (`0x10144000`, MCU device address `0x4A`)
//! - `reg[1]` (optional): Top LCD backlight luminance register (`0x10202240`)
//! - `reg[2]` (optional): Bottom LCD backlight luminance register (`0x10202A40`)

use core::{
    cell::UnsafeCell,
    ptr::{NonNull, read_volatile, write_volatile},
    sync::atomic::{AtomicBool, Ordering},
};

use log::{info, warn};
use rdrive::probe::OnProbeError;

use super::{
    fdt::FdtProbe,
    init_epoch_offset,
    nintendo_mcu_decode::{BatteryInfo, decode_battery_status, decode_mcu_rtc, encode_led_pattern},
};
use crate::mmio::iomap;

const I2C_REG_DATA: usize = 0;
const I2C_REG_CNT: usize = 1;
const MCU_WRITE_ADDR: u8 = 0x4a;
const MCU_READ_ADDR: u8 = 0x4b;

const MCU_REG_BATTERY_TEMP: u8 = 0x0a;
const MCU_REG_BATTERY_PCT: u8 = 0x0b;
const MCU_REG_BATTERY_VOLT: u8 = 0x0d;
const MCU_REG_HW_STATUS: u8 = 0x0f;
const MCU_REG_LED_PATTERN: u8 = 0x2d;
const MCU_REG_RTC_START: u8 = 0x30;

const BUS_WAIT_LIMIT: usize = 100_000;
const BUS_RETRIES: usize = 8;

/// Maximum safe Old 3DS LCD backlight luminance register value (`0xAC` = 172).
pub const MAX_BACKLIGHT: u32 = 0xac;

/// Cached state of the write-only 3DS notification RGB LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedState {
    pub brightness: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

struct McuInner {
    i2c_base: Option<NonNull<u8>>,
    top_bl: Option<NonNull<u8>>,
    bot_bl: Option<NonNull<u8>>,
    led: LedState,
}

struct McuLock {
    locked: AtomicBool,
    inner: UnsafeCell<McuInner>,
}

// SAFETY: All access to `inner` is serialized by `locked` spinlock; MMIO
// mappings created during FDT probe are permanent.
unsafe impl Sync for McuLock {}

static MCU: McuLock = McuLock {
    locked: AtomicBool::new(false),
    inner: UnsafeCell::new(McuInner {
        i2c_base: None,
        top_bl: None,
        bot_bl: None,
        led: LedState {
            brightness: 255,
            red: 0,
            green: 0,
            blue: 0,
        },
    }),
};

fn with_mcu<R>(f: impl FnOnce(&mut McuInner) -> R) -> R {
    while MCU
        .locked
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
    // SAFETY: Exclusive access guaranteed by `MCU.locked`.
    let res = f(unsafe { &mut *MCU.inner.get() });
    MCU.locked.store(false, Ordering::Release);
    res
}

crate::model_register!(
    name: "Nintendo 3DS MCU",
    level: ProbeLevel::PostKernel,
    priority: ProbePriority::DEFAULT,
    probe_kinds: &[ProbeKind::Fdt {
        compatibles: &["nintendo,3ds-mcu"],
        on_probe: probe,
    }],
);

fn probe(probe: FdtProbe<'_>) -> Result<(), OnProbeError> {
    let info = probe.info();
    let mut regs = info.node.regs().into_iter();
    let Some(i2c_reg) = regs.next() else {
        return Err(OnProbeError::other(alloc::format!(
            "[{}] missing I2C2 reg",
            info.node.name()
        )));
    };
    let i2c_base = iomap(
        i2c_reg.address as usize,
        i2c_reg.size.unwrap_or(0x20) as usize,
    )?;
    let top_bl = regs
        .next()
        .and_then(|r| iomap(r.address as usize, r.size.unwrap_or(0x10) as usize).ok());
    let bot_bl = regs
        .next()
        .and_then(|r| iomap(r.address as usize, r.size.unwrap_or(0x10) as usize).ok());

    let rtc_ts = with_mcu(|mcu| {
        mcu.i2c_base = Some(i2c_base);
        mcu.top_bl = top_bl;
        mcu.bot_bl = bot_bl;
        read_rtc_locked(i2c_base)
    });

    match rtc_ts {
        Some(ts) => {
            if let Err(err) = init_epoch_offset(info.node.name(), ts) {
                warn!("3DS MCU RTC epoch init failed: {err:?}");
            } else {
                info!("3DS MCU RTC initialized (unix={ts})");
            }
        }
        None => warn!("3DS MCU RTC read failed or invalid BCD; keeping default clock"),
    }

    Ok(())
}

/// Returns true if the Old 3DS MCU has been probed.
pub fn available() -> bool {
    with_mcu(|mcu| mcu.i2c_base.is_some())
}

/// Returns true if Old 3DS LCD backlight registers have been mapped.
pub fn backlight_available() -> bool {
    with_mcu(|mcu| mcu.top_bl.is_some() && mcu.bot_bl.is_some())
}

/// Reads current battery telemetry from the 3DS MCU.
pub fn read_battery() -> Option<BatteryInfo> {
    with_mcu(|mcu| {
        let base = mcu.i2c_base?;
        let mut temp = [0u8; 1];
        let mut pct = [0u8; 1];
        let mut volt = [0u8; 1];
        let mut hw = [0u8; 1];
        if !i2c_read_buf(base, MCU_REG_BATTERY_TEMP, &mut temp)
            || !i2c_read_buf(base, MCU_REG_BATTERY_PCT, &mut pct)
            || !i2c_read_buf(base, MCU_REG_BATTERY_VOLT, &mut volt)
            || !i2c_read_buf(base, MCU_REG_HW_STATUS, &mut hw)
        {
            return None;
        }
        Some(decode_battery_status(temp[0], pct[0], volt[0], hw[0]))
    })
}

/// Returns the cached notification LED state.
pub fn led_state() -> Option<LedState> {
    with_mcu(|mcu| mcu.i2c_base.map(|_| mcu.led))
}

/// Updates the notification LED master brightness (`0..=255`) and applies it.
pub fn set_led_brightness(brightness: u8) -> Result<(), &'static str> {
    with_mcu(|mcu| {
        let base = mcu.i2c_base.ok_or("3DS MCU not available")?;
        mcu.led.brightness = brightness;
        let pat = encode_led_pattern(mcu.led.red, mcu.led.green, mcu.led.blue, mcu.led.brightness);
        if i2c_write_buf(base, MCU_REG_LED_PATTERN, &pat) {
            Ok(())
        } else {
            Err("3DS MCU I2C write failed")
        }
    })
}

/// Updates the notification LED RGB intensity (`0..=255` each) and applies it.
pub fn set_led_intensity(red: u8, green: u8, blue: u8) -> Result<(), &'static str> {
    with_mcu(|mcu| {
        let base = mcu.i2c_base.ok_or("3DS MCU not available")?;
        mcu.led.red = red;
        mcu.led.green = green;
        mcu.led.blue = blue;
        let pat = encode_led_pattern(mcu.led.red, mcu.led.green, mcu.led.blue, mcu.led.brightness);
        if i2c_write_buf(base, MCU_REG_LED_PATTERN, &pat) {
            Ok(())
        } else {
            Err("3DS MCU I2C write failed")
        }
    })
}

/// Reads top or bottom LCD backlight luminance (`0..=MAX_BACKLIGHT`).
pub fn read_backlight(top: bool) -> Option<u32> {
    with_mcu(|mcu| {
        let ptr = if top { mcu.top_bl? } else { mcu.bot_bl? };
        // SAFETY: Mapped during FDT probe to the 32-bit LCD backlight register.
        let val = unsafe { read_volatile(ptr.as_ptr().cast::<u32>()) };
        Some((val & 0xff).min(MAX_BACKLIGHT))
    })
}

/// Writes top or bottom LCD backlight luminance (clamped to `0..=MAX_BACKLIGHT`).
pub fn write_backlight(top: bool, level: u32) -> Result<(), &'static str> {
    with_mcu(|mcu| {
        let ptr =
            if top { mcu.top_bl } else { mcu.bot_bl }.ok_or("3DS LCD backlight not available")?;
        let clamped = level.min(MAX_BACKLIGHT);
        // SAFETY: Mapped during FDT probe to the 32-bit LCD backlight register.
        unsafe { write_volatile(ptr.as_ptr().cast::<u32>(), clamped) };
        Ok(())
    })
}

fn read_rtc_locked(base: NonNull<u8>) -> Option<u64> {
    let mut raw = [0u8; 7];
    if !i2c_read_buf(base, MCU_REG_RTC_START, &mut raw) {
        return None;
    }
    decode_mcu_rtc(&raw)
}

#[inline]
fn i2c_read_reg(base: NonNull<u8>, offset: usize) -> u8 {
    // SAFETY: `offset` is 0 or 1 inside the mapped I2C2 MMIO window.
    unsafe { read_volatile(base.as_ptr().add(offset)) }
}

#[inline]
fn i2c_write_reg(base: NonNull<u8>, offset: usize, val: u8) {
    // SAFETY: `offset` is 0 or 1 inside the mapped I2C2 MMIO window.
    unsafe { write_volatile(base.as_ptr().add(offset), val) }
}

fn i2c_wait_busy(base: NonNull<u8>) -> bool {
    for _ in 0..BUS_WAIT_LIMIT {
        if (i2c_read_reg(base, I2C_REG_CNT) & 0x80) == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn i2c_get_result(base: NonNull<u8>) -> bool {
    i2c_wait_busy(base) && ((i2c_read_reg(base, I2C_REG_CNT) >> 4) & 1) != 0
}

fn i2c_select_device(base: NonNull<u8>, dev_addr: u8) -> bool {
    if !i2c_wait_busy(base) {
        return false;
    }
    i2c_write_reg(base, I2C_REG_DATA, dev_addr);
    i2c_write_reg(base, I2C_REG_CNT, 0xc2);
    i2c_get_result(base)
}

fn i2c_select_register(base: NonNull<u8>, reg: u8) -> bool {
    if !i2c_wait_busy(base) {
        return false;
    }
    i2c_write_reg(base, I2C_REG_DATA, reg);
    i2c_write_reg(base, I2C_REG_CNT, 0xc0);
    i2c_get_result(base)
}

fn i2c_abort(base: NonNull<u8>) {
    let _ = i2c_wait_busy(base);
    i2c_write_reg(base, I2C_REG_CNT, 0xc5);
    let _ = i2c_wait_busy(base);
}

fn i2c_read_buf(base: NonNull<u8>, reg: u8, buf: &mut [u8]) -> bool {
    if buf.is_empty() {
        return true;
    }
    let mut selected = false;
    for _ in 0..BUS_RETRIES {
        if i2c_select_device(base, MCU_WRITE_ADDR)
            && i2c_select_register(base, reg)
            && i2c_select_device(base, MCU_READ_ADDR)
        {
            selected = true;
            break;
        }
        i2c_abort(base);
    }
    if !selected {
        return false;
    }

    let last = buf.len() - 1;
    for byte in &mut buf[..last] {
        if !i2c_wait_busy(base) {
            i2c_abort(base);
            return false;
        }
        i2c_write_reg(base, I2C_REG_CNT, 0xf0);
        if !i2c_wait_busy(base) {
            i2c_abort(base);
            return false;
        }
        *byte = i2c_read_reg(base, I2C_REG_DATA);
    }

    if !i2c_wait_busy(base) {
        i2c_abort(base);
        return false;
    }
    i2c_write_reg(base, I2C_REG_CNT, 0xe1);
    if !i2c_wait_busy(base) {
        i2c_abort(base);
        return false;
    }
    buf[last] = i2c_read_reg(base, I2C_REG_DATA);
    true
}

fn i2c_write_buf(base: NonNull<u8>, reg: u8, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    for _ in 0..BUS_RETRIES {
        if i2c_select_device(base, MCU_WRITE_ADDR) && i2c_select_register(base, reg) {
            let last = data.len() - 1;
            let mut ok = true;
            for &byte in &data[..last] {
                if !i2c_wait_busy(base) {
                    ok = false;
                    break;
                }
                i2c_write_reg(base, I2C_REG_DATA, byte);
                i2c_write_reg(base, I2C_REG_CNT, 0xc0);
                if !i2c_get_result(base) {
                    ok = false;
                    break;
                }
            }
            if ok && i2c_wait_busy(base) {
                i2c_write_reg(base, I2C_REG_DATA, data[last]);
                i2c_write_reg(base, I2C_REG_CNT, 0xc1);
                if i2c_get_result(base) {
                    return true;
                }
            }
        }
        i2c_abort(base);
    }
    false
}
