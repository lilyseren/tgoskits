//! Standard Linux `/sys/class/{leds,power_supply,backlight}` interfaces.
//!
//! Hardware backends are platform-specific; boards without registered devices
//! expose empty class directories with zero runtime overhead.

#[cfg(target_arch = "arm")]
use alloc::format;
use alloc::{borrow::Cow, boxed::Box, sync::Arc};

#[cfg(target_arch = "arm")]
use axfs_ng_vfs::NodePermission;
use axfs_ng_vfs::{VfsError, VfsResult};

use crate::pseudofs::{DirMaker, NodeOpsMux, SimpleDir, SimpleDirOps, SimpleFs};
#[cfg(target_arch = "arm")]
use crate::pseudofs::{
    DirectRwFsFileOps, RwFile, SimpleFileOperation, SimpleFileOps, SpecialFsFile,
};

pub(crate) fn leds_class_dir_maker(fs: Arc<SimpleFs>) -> DirMaker {
    SimpleDir::new_maker(fs.clone(), Arc::new(LedsClassDir { fs }))
}

pub(crate) fn power_supply_class_dir_maker(fs: Arc<SimpleFs>) -> DirMaker {
    SimpleDir::new_maker(fs.clone(), Arc::new(PowerSupplyClassDir { fs }))
}

pub(crate) fn backlight_class_dir_maker(fs: Arc<SimpleFs>) -> DirMaker {
    SimpleDir::new_maker(fs.clone(), Arc::new(BacklightClassDir { fs }))
}

#[cfg(target_arch = "arm")]
struct SysfsAttrFile {
    ops: Arc<dyn SimpleFileOps>,
}

#[cfg(target_arch = "arm")]
impl DirectRwFsFileOps for SysfsAttrFile {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> VfsResult<usize> {
        let data = self.ops.read_all()?;
        if offset >= data.len() as u64 {
            return Ok(0);
        }
        let data = &data[offset as usize..];
        let len = buf.len().min(data.len());
        buf[..len].copy_from_slice(&data[..len]);
        Ok(len)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> VfsResult<usize> {
        if offset != 0 {
            return Err(VfsError::InvalidInput);
        }
        self.ops.write_all(buf)?;
        Ok(buf.len())
    }
}

#[cfg(target_arch = "arm")]
fn attr(fs: Arc<SimpleFs>, perm: u16, ops: impl SimpleFileOps) -> NodeOpsMux {
    SpecialFsFile::new_regular_with_perm(
        fs,
        SysfsAttrFile { ops: Arc::new(ops) },
        NodePermission::from_bits_truncate(perm),
    )
    .into()
}

#[cfg(target_arch = "arm")]
fn ro_attr(
    fs: Arc<SimpleFs>,
    read: impl Fn() -> VfsResult<alloc::string::String> + Send + Sync + 'static,
) -> NodeOpsMux {
    attr(
        fs,
        0o444,
        RwFile::new(move |req| match req {
            SimpleFileOperation::Read => Ok(Some(read()?.into_bytes())),
            SimpleFileOperation::Write(_) => Err(VfsError::PermissionDenied),
        }),
    )
}

#[cfg(target_arch = "arm")]
fn parse_u32(data: &[u8]) -> VfsResult<u32> {
    core::str::from_utf8(data)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .ok_or(VfsError::InvalidInput)
}

#[cfg(target_arch = "arm")]
fn parse_rgb(data: &[u8]) -> VfsResult<(u8, u8, u8)> {
    let text = core::str::from_utf8(data).map_err(|_| VfsError::InvalidInput)?;
    let mut parts = text.split_whitespace();
    let r = parts
        .next()
        .and_then(|v| v.parse::<u8>().ok())
        .ok_or(VfsError::InvalidInput)?;
    let g = parts
        .next()
        .and_then(|v| v.parse::<u8>().ok())
        .ok_or(VfsError::InvalidInput)?;
    let b = parts
        .next()
        .and_then(|v| v.parse::<u8>().ok())
        .ok_or(VfsError::InvalidInput)?;
    if parts.next().is_some() {
        return Err(VfsError::InvalidInput);
    }
    Ok((r, g, b))
}

// ========================================================================
// /sys/class/leds
// ========================================================================

struct LedsClassDir {
    #[allow(dead_code)]
    fs: Arc<SimpleFs>,
}

impl SimpleDirOps for LedsClassDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        #[cfg(target_arch = "arm")]
        if ax_driver::time::nintendo_mcu::available() {
            return Box::new(["3ds:notification"].into_iter().map(Cow::Borrowed));
        }
        Box::new(core::iter::empty())
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        #[cfg(target_arch = "arm")]
        if name == "3ds:notification" && ax_driver::time::nintendo_mcu::available() {
            return Ok(NodeOpsMux::Dir(SimpleDir::new_maker(
                self.fs.clone(),
                Arc::new(NintendoLedDir {
                    fs: self.fs.clone(),
                }),
            )));
        }
        let _ = name;
        Err(VfsError::NotFound)
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}

#[cfg(target_arch = "arm")]
struct NintendoLedDir {
    fs: Arc<SimpleFs>,
}

#[cfg(target_arch = "arm")]
impl SimpleDirOps for NintendoLedDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        Box::new(
            [
                "brightness",
                "max_brightness",
                "multi_index",
                "multi_intensity",
            ]
            .into_iter()
            .map(Cow::Borrowed),
        )
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        let fs = self.fs.clone();
        match name {
            "max_brightness" => Ok(ro_attr(fs, || Ok("255\n".into()))),
            "multi_index" => Ok(ro_attr(fs, || Ok("red green blue\n".into()))),
            "brightness" => Ok(attr(
                fs,
                0o644,
                RwFile::new(|req| match req {
                    SimpleFileOperation::Read => {
                        let state = ax_driver::time::nintendo_mcu::led_state()
                            .ok_or(VfsError::NoSuchDevice)?;
                        Ok(Some(format!("{}\n", state.brightness).into_bytes()))
                    }
                    SimpleFileOperation::Write(data) => {
                        let val = parse_u32(data)?;
                        let level = u8::try_from(val).map_err(|_| VfsError::InvalidInput)?;
                        ax_driver::time::nintendo_mcu::set_led_brightness(level)
                            .map_err(|_| VfsError::Io)?;
                        Ok(None)
                    }
                }),
            )),
            "multi_intensity" => Ok(attr(
                fs,
                0o644,
                RwFile::new(|req| match req {
                    SimpleFileOperation::Read => {
                        let state = ax_driver::time::nintendo_mcu::led_state()
                            .ok_or(VfsError::NoSuchDevice)?;
                        Ok(Some(
                            format!("{} {} {}\n", state.red, state.green, state.blue).into_bytes(),
                        ))
                    }
                    SimpleFileOperation::Write(data) => {
                        let (r, g, b) = parse_rgb(data)?;
                        ax_driver::time::nintendo_mcu::set_led_intensity(r, g, b)
                            .map_err(|_| VfsError::Io)?;
                        Ok(None)
                    }
                }),
            )),
            _ => Err(VfsError::NotFound),
        }
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}

// ========================================================================
// /sys/class/power_supply
// ========================================================================

struct PowerSupplyClassDir {
    #[allow(dead_code)]
    fs: Arc<SimpleFs>,
}

impl SimpleDirOps for PowerSupplyClassDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        #[cfg(target_arch = "arm")]
        if ax_driver::time::nintendo_mcu::available() {
            return Box::new(["3ds-battery"].into_iter().map(Cow::Borrowed));
        }
        Box::new(core::iter::empty())
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        #[cfg(target_arch = "arm")]
        if name == "3ds-battery" && ax_driver::time::nintendo_mcu::available() {
            return Ok(NodeOpsMux::Dir(SimpleDir::new_maker(
                self.fs.clone(),
                Arc::new(NintendoBatteryDir {
                    fs: self.fs.clone(),
                }),
            )));
        }
        let _ = name;
        Err(VfsError::NotFound)
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}

#[cfg(target_arch = "arm")]
struct NintendoBatteryDir {
    fs: Arc<SimpleFs>,
}

#[cfg(target_arch = "arm")]
impl SimpleDirOps for NintendoBatteryDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        Box::new(
            [
                "capacity",
                "online",
                "present",
                "status",
                "temp",
                "type",
                "voltage_now",
            ]
            .into_iter()
            .map(Cow::Borrowed),
        )
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        let fs = self.fs.clone();
        match name {
            "type" => Ok(ro_attr(fs, || Ok("Battery\n".into()))),
            "present" => Ok(ro_attr(fs, || Ok("1\n".into()))),
            "capacity" => Ok(ro_attr(fs, || {
                let info = ax_driver::time::nintendo_mcu::read_battery().ok_or(VfsError::Io)?;
                Ok(format!("{}\n", info.capacity))
            })),
            "status" => Ok(ro_attr(fs, || {
                let info = ax_driver::time::nintendo_mcu::read_battery().ok_or(VfsError::Io)?;
                Ok(format!("{}\n", info.status))
            })),
            "voltage_now" => Ok(ro_attr(fs, || {
                let info = ax_driver::time::nintendo_mcu::read_battery().ok_or(VfsError::Io)?;
                Ok(format!("{}\n", info.voltage_uv))
            })),
            "temp" => Ok(ro_attr(fs, || {
                let info = ax_driver::time::nintendo_mcu::read_battery().ok_or(VfsError::Io)?;
                Ok(format!("{}\n", info.temp_tenths_c))
            })),
            "online" => Ok(ro_attr(fs, || {
                let info = ax_driver::time::nintendo_mcu::read_battery().ok_or(VfsError::Io)?;
                Ok(format!("{}\n", u8::from(info.online)))
            })),
            _ => Err(VfsError::NotFound),
        }
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}

// ========================================================================
// /sys/class/backlight
// ========================================================================

struct BacklightClassDir {
    #[allow(dead_code)]
    fs: Arc<SimpleFs>,
}

impl SimpleDirOps for BacklightClassDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        #[cfg(target_arch = "arm")]
        if ax_driver::time::nintendo_mcu::backlight_available() {
            return Box::new(["3ds-bottom", "3ds-top"].into_iter().map(Cow::Borrowed));
        }
        Box::new(core::iter::empty())
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        #[cfg(target_arch = "arm")]
        if ax_driver::time::nintendo_mcu::backlight_available() {
            let top = match name {
                "3ds-top" => true,
                "3ds-bottom" => false,
                _ => return Err(VfsError::NotFound),
            };
            return Ok(NodeOpsMux::Dir(SimpleDir::new_maker(
                self.fs.clone(),
                Arc::new(NintendoBacklightDir {
                    fs: self.fs.clone(),
                    top,
                }),
            )));
        }
        let _ = name;
        Err(VfsError::NotFound)
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}

#[cfg(target_arch = "arm")]
struct NintendoBacklightDir {
    fs: Arc<SimpleFs>,
    top: bool,
}

#[cfg(target_arch = "arm")]
impl SimpleDirOps for NintendoBacklightDir {
    fn child_names<'a>(&'a self) -> Box<dyn Iterator<Item = Cow<'a, str>> + 'a> {
        Box::new(
            ["actual_brightness", "brightness", "max_brightness"]
                .into_iter()
                .map(Cow::Borrowed),
        )
    }

    fn lookup_child(&self, name: &str) -> VfsResult<NodeOpsMux> {
        let fs = self.fs.clone();
        let top = self.top;
        match name {
            "max_brightness" => Ok(ro_attr(fs, || {
                Ok(format!(
                    "{}\n",
                    ax_driver::time::nintendo_mcu::MAX_BACKLIGHT
                ))
            })),
            "actual_brightness" => Ok(ro_attr(fs, move || {
                let val = ax_driver::time::nintendo_mcu::read_backlight(top)
                    .ok_or(VfsError::NoSuchDevice)?;
                Ok(format!("{val}\n"))
            })),
            "brightness" => Ok(attr(
                fs,
                0o644,
                RwFile::new(move |req| match req {
                    SimpleFileOperation::Read => {
                        let val = ax_driver::time::nintendo_mcu::read_backlight(top)
                            .ok_or(VfsError::NoSuchDevice)?;
                        Ok(Some(format!("{val}\n").into_bytes()))
                    }
                    SimpleFileOperation::Write(data) => {
                        let val = parse_u32(data)?;
                        if val > ax_driver::time::nintendo_mcu::MAX_BACKLIGHT {
                            return Err(VfsError::InvalidInput);
                        }
                        ax_driver::time::nintendo_mcu::write_backlight(top, val)
                            .map_err(|_| VfsError::Io)?;
                        Ok(None)
                    }
                }),
            )),
            _ => Err(VfsError::NotFound),
        }
    }

    fn is_cacheable(&self) -> bool {
        false
    }
}
