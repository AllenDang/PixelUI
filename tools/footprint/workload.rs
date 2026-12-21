//! Shared workload constants and 60 Hz stimulus, independent of both toolkits.

use std::time::{Duration, Instant};

pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 600;
pub const LABEL: &str = "你好，世界";
pub const INPUT: &str = "输入文字";
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Blank,
    Text,
    Redraw,
}

impl Case {
    pub fn from_args() -> Result<Self, &'static str> {
        match std::env::args().nth(1).as_deref() {
            Some("blank") => Ok(Self::Blank),
            Some("text") => Ok(Self::Text),
            Some("redraw") => Ok(Self::Redraw),
            _ => Err("expected blank, text, or redraw"),
        }
    }
}

pub fn drive(mut tick: impl FnMut(u64) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let mut next = Instant::now() + PERIOD;
        let mut value = 0;
        loop {
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            value += 1;
            if !tick(value) {
                break;
            }
            // Never send a burst after falling behind.
            next = (next + PERIOD).max(Instant::now() + PERIOD / 2);
        }
    });
}
