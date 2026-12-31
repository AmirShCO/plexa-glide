use glide_engine::Mode;
use std::sync::atomic::{AtomicU64, Ordering};

const MODE: u64 = 0b11;
const HOOK: u64 = 1 << 2;
const HOTKEY: u64 = 1 << 3;
const EMERGENCY: u64 = 1 << 4;
const SHUTDOWN: u64 = 1 << 5;
const STARTUP_PENDING: u64 = 1 << 6;
const FLAGS: u64 = 0xff;
const EPOCH: u64 = FLAGS + 1;

pub struct Safety(AtomicU64);

impl Default for Safety {
    fn default() -> Self {
        Self(AtomicU64::new(Mode::Monitor as u64))
    }
}

impl Safety {
    pub fn ticket(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }

    pub fn mode(&self) -> Mode {
        Self::ticket_mode(self.ticket())
    }

    pub fn ticket_mode(ticket: u64) -> Mode {
        match ticket & MODE {
            1 => Mode::Monitor,
            2 => Mode::Protect,
            3 => Mode::Calibrate,
            _ => Mode::Off,
        }
    }

    pub fn can_reject(&self, ticket: u64) -> bool {
        ticket == self.ticket() && eligible(ticket) && Self::ticket_mode(ticket) == Mode::Protect
    }

    pub fn emergency(&self) -> bool {
        self.ticket() & EMERGENCY != 0
    }

    pub fn hook_ok(&self) -> bool {
        self.ticket() & HOOK != 0
    }

    pub fn hotkey_ok(&self) -> bool {
        self.ticket() & HOTKEY != 0
    }

    pub fn hook_ready(&self, ready: bool) {
        self.ready(HOOK, ready);
    }

    pub fn hotkey_ready(&self, ready: bool) {
        self.ready(HOTKEY, ready);
    }

    fn ready(&self, flag: u64, ready: bool) {
        self.update(|state| {
            if ready {
                Some(state | flag)
            } else if Self::ticket_mode(state) == Mode::Protect {
                Some((state & !(flag | MODE)) | Mode::Monitor as u64)
            } else {
                Some(state & !flag)
            }
        });
    }

    pub fn set_mode(&self, mode: Mode) -> bool {
        self.update(|state| {
            let state = if mode == Mode::Protect {
                state & !EMERGENCY
            } else {
                state
            };
            if state & SHUTDOWN != 0
                || (mode == Mode::Protect
                    && (!eligible(state) || Self::ticket_mode(state) == Mode::Calibrate))
                || (mode == Mode::Calibrate && state & HOOK == 0)
            {
                return None;
            }
            Some((state & !(MODE | STARTUP_PENDING)) | mode as u64)
        })
    }

    pub fn toggle(&self) -> bool {
        self.update(|state| {
            if state & (SHUTDOWN | EMERGENCY) != 0 || Self::ticket_mode(state) == Mode::Calibrate {
                return None;
            }
            let mode = if Self::ticket_mode(state) == Mode::Protect {
                Mode::Monitor
            } else if eligible(state) {
                Mode::Protect
            } else {
                return None;
            };
            Some((state & !(MODE | STARTUP_PENDING)) | mode as u64)
        })
    }

    pub fn emergency_disable(&self) {
        self.update(|state| Some((state & !(MODE | STARTUP_PENDING)) | EMERGENCY));
    }

    #[cfg(windows)]
    pub(crate) fn schedule_startup(&self) {
        self.update(|state| Some(state | STARTUP_PENDING));
    }

    #[cfg(windows)]
    pub(crate) fn enable_at_startup(&self) -> bool {
        self.update(|state| {
            (state & STARTUP_PENDING != 0
                && eligible(state)
                && Self::ticket_mode(state) == Mode::Monitor)
                .then_some((state & !(MODE | STARTUP_PENDING)) | Mode::Protect as u64)
        })
    }

    pub fn shutdown(&self) {
        self.update(|state| Some((state & !MODE) | SHUTDOWN));
    }

    pub fn is_shutdown(&self) -> bool {
        self.ticket() & SHUTDOWN != 0
    }

    pub fn invalidate(&self) {
        self.update(Some);
    }

    fn update(&self, f: impl Fn(u64) -> Option<u64>) -> bool {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                f(old).map(|updated| (old & !FLAGS).wrapping_add(EPOCH) | (updated & FLAGS))
            })
            .is_ok()
    }
}

fn eligible(state: u64) -> bool {
    state & (HOOK | HOTKEY | EMERGENCY | SHUTDOWN) == HOOK | HOTKEY
}
