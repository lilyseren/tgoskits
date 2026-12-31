use super::datetime::datetime_to_unix_timestamp;

/// Decoded Nintendo 3DS MCU battery telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryInfo {
    /// Battery charge percentage (`0..=100`).
    pub capacity: u8,
    /// Battery temperature in tenths of degrees Celsius.
    pub temp_tenths_c: i32,
    /// System/battery voltage in microvolts.
    pub voltage_uv: u32,
    /// Whether an external AC charger is connected.
    pub online: bool,
    /// Whether the battery is actively charging.
    pub charging: bool,
    /// Linux `power_supply` status string.
    pub status: &'static str,
}

fn decode_bcd(raw: u8) -> Option<u32> {
    let hi = raw >> 4;
    let lo = raw & 0x0f;
    if hi > 9 || lo > 9 {
        return None;
    }
    Some(u32::from(hi) * 10 + u32::from(lo))
}

/// Decodes the 7-byte BCD RTC register block from 3DS MCU `0x30..=0x36`:
/// `[second, minute, hour, weekday, day, month, year_since_2000]`.
pub fn decode_mcu_rtc(raw: &[u8; 7]) -> Option<u64> {
    let second = decode_bcd(raw[0])?;
    let minute = decode_bcd(raw[1])?;
    let hour = decode_bcd(raw[2])?;
    let day = decode_bcd(raw[4])?;
    let month = decode_bcd(raw[5])?;
    let year_since_2000 = decode_bcd(raw[6])?;

    let year = 2000 + year_since_2000 as i32;
    datetime_to_unix_timestamp(year, month, day, hour, minute, second)
}

/// Scales an RGB channel by `brightness` (`0..=255`) using rounded integer math.
fn scale_channel(intensity: u8, brightness: u8) -> u8 {
    ((u16::from(intensity) * u16::from(brightness) + 127) / 255) as u8
}

/// Builds a 100-byte static RGB notification LED pattern for MCU register `0x2D`.
pub fn encode_led_pattern(r: u8, g: u8, b: u8, brightness: u8) -> [u8; 100] {
    let sr = scale_channel(r, brightness);
    let sg = scale_channel(g, brightness);
    let sb = scale_channel(b, brightness);

    let mut pattern = [0u8; 100];
    // delay=1 (1/16s), smoothing=0, loop_delay=0 (continuous), blink_speed=0.
    pattern[0] = 0x01;
    pattern[1] = 0x00;
    pattern[2] = 0x00;
    pattern[3] = 0x00;
    pattern[4..36].fill(sr);
    pattern[36..68].fill(sg);
    pattern[68..100].fill(sb);
    pattern
}

/// Decodes MCU battery telemetry registers (`0x0A`, `0x0B`, `0x0D`, `0x0F`).
pub fn decode_battery_status(
    temp_raw: u8,
    cap_raw: u8,
    volt_raw: u8,
    hw_status: u8,
) -> BatteryInfo {
    let capacity = cap_raw.min(100);
    let temp_tenths_c = i32::from(temp_raw as i8) * 10;
    let voltage_uv = (u32::from(volt_raw) * 5_000_000) / 256;
    let online = (hw_status & (1 << 3)) != 0;
    let charging = (hw_status & (1 << 4)) != 0;
    let status = if charging {
        "Charging"
    } else if online && capacity >= 100 {
        "Full"
    } else if online {
        "Not charging"
    } else {
        "Discharging"
    };
    BatteryInfo {
        capacity,
        temp_tenths_c,
        voltage_uv,
        online,
        charging,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_battery_status, decode_mcu_rtc, encode_led_pattern};

    #[test]
    fn decodes_valid_bcd_rtc() {
        // 2026-12-31 14:30:45 UTC
        let raw = [0x45, 0x30, 0x14, 0x04, 0x31, 0x12, 0x26];
        assert_eq!(decode_mcu_rtc(&raw), Some(1_798_727_445));
    }

    #[test]
    fn decodes_leap_day() {
        // 2024-02-29 00:00:00 UTC
        let raw = [0x00, 0x00, 0x00, 0x04, 0x29, 0x02, 0x24];
        assert_eq!(decode_mcu_rtc(&raw), Some(1_709_164_800));
    }

    #[test]
    fn rejects_invalid_bcd_and_calendar_dates() {
        assert_eq!(
            decode_mcu_rtc(&[0x5a, 0x00, 0x00, 0x00, 0x01, 0x01, 0x26]),
            None
        );
        assert_eq!(
            decode_mcu_rtc(&[0x00, 0x00, 0x00, 0x00, 0x29, 0x02, 0x25]),
            None
        );
        assert_eq!(
            decode_mcu_rtc(&[0x00, 0x00, 0x24, 0x00, 0x01, 0x01, 0x26]),
            None
        );
    }

    #[test]
    fn encodes_scaled_led_pattern() {
        let pat = encode_led_pattern(255, 128, 64, 128);
        assert_eq!(&pat[0..4], &[1, 0, 0, 0]);
        assert!(pat[4..36].iter().all(|&v| v == 128));
        assert!(pat[36..68].iter().all(|&v| v == 64));
        assert!(pat[68..100].iter().all(|&v| v == 32));
    }

    #[test]
    fn decodes_battery_states() {
        let chg = decode_battery_status(29, 82, 200, (1 << 3) | (1 << 4));
        assert_eq!(chg.capacity, 82);
        assert_eq!(chg.temp_tenths_c, 290);
        assert_eq!(chg.voltage_uv, 3_906_250);
        assert!(chg.online && chg.charging);
        assert_eq!(chg.status, "Charging");

        let full = decode_battery_status(25, 100, 215, 1 << 3);
        assert_eq!(full.status, "Full");

        let dis = decode_battery_status(31, 65, 195, 0);
        assert_eq!(dis.status, "Discharging");
    }
}
