mod safety;
use glide_engine::Mode;
pub use safety::Safety;

#[derive(Clone, Copy, Debug, Default)]
pub struct LaunchOptions {
    pub autostart: bool,
    pub minimized: bool,
    monitor_only: bool,
    disable: bool,
}

impl LaunchOptions {
    pub fn parse(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> Self {
        let mut options = Self::default();
        for arg in args {
            let arg = arg.as_ref();
            if arg == "--autostart" {
                options.autostart = true;
            } else if arg == "--minimized" {
                options.minimized = true;
            } else if arg == "--monitor-only" {
                options.monitor_only = true;
            } else if arg == "--disable-protection" {
                options.disable = true;
            }
        }
        options
    }

    pub fn requested_mode(self) -> Option<Mode> {
        if self.disable {
            Some(Mode::Off)
        } else {
            self.monitor_only.then_some(Mode::Monitor)
        }
    }
}

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::*;
