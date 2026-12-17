mod binding;

pub use binding::*;

#[cfg(target_arch = "arm")]
mod nintendo;
