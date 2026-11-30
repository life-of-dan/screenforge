//! Time as the compositor, the input devices and this program all count it: nanoseconds of
//! `CLOCK_MONOTONIC`.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Nanos = u64;

pub const SECOND: Nanos = 1_000_000_000;

pub fn now() -> Nanos {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid place to write to, and this clock always exists.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec as Nanos * SECOND + time.tv_nsec as Nanos
}

/// When an `Instant` of the recent past was.
pub fn of(instant: Instant) -> Nanos {
    now().saturating_sub(instant.elapsed().as_nanos() as Nanos)
}

pub fn sleep_until(at: Nanos) {
    if let Some(wait) = at.checked_sub(now()) {
        std::thread::sleep(Duration::from_nanos(wait));
    }
}

/// The wall clock when `at` was, in milliseconds since 1970.
pub fn wall(at: Nanos) -> f64 {
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    wall.as_secs_f64() * 1000.0 - (now() as f64 - at as f64) / 1e6
}

/// What of the recording's time has passed: all of it but pauses.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    start: Nanos,
    /// Pauses, each with where it ended unless it goes on.
    pauses: Vec<(Nanos, Option<Nanos>)>,
}

impl Timeline {
    pub fn starting(start: Nanos) -> Self {
        Self {
            start,
            pauses: Vec::new(),
        }
    }

    pub fn start(&self) -> Nanos {
        self.start
    }

    pub fn is_paused(&self) -> bool {
        self.pauses.last().is_some_and(|(_, end)| end.is_none())
    }

    pub fn pause(&mut self, at: Nanos) {
        if !self.is_paused() {
            self.pauses.push((at.max(self.start), None));
        }
    }

    pub fn resume(&mut self, at: Nanos) {
        if let Some((start, end @ None)) = self.pauses.last_mut() {
            *end = Some(at.max(*start));
        }
    }

    /// How far into the recording `at` is. None before it began and in pauses.
    pub fn place(&self, at: Nanos) -> Option<Nanos> {
        let mut place = at.checked_sub(self.start)?;
        for (from, to) in &self.pauses {
            match to {
                _ if at < *from => break,
                Some(to) if at >= *to => place -= to - from,
                _ => return None,
            }
        }
        Some(place)
    }

    /// When the recording is `place` long. None when it has been paused before getting there.
    pub fn when(&self, place: Nanos) -> Option<Nanos> {
        let mut at = self.start + place;
        for (from, to) in &self.pauses {
            if at < *from {
                break;
            }
            at += (*to)? - from;
        }
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_take_no_time() {
        let mut line = Timeline::starting(100);
        line.pause(150);
        line.resume(250);
        line.pause(300);
        assert_eq!(line.place(99), None);
        assert_eq!(line.place(100), Some(0));
        assert_eq!(line.place(149), Some(49));
        assert_eq!(line.place(200), None);
        assert_eq!(line.place(250), Some(50));
        assert_eq!(line.place(299), Some(99));
        assert_eq!(line.place(1000), None);
        assert!(line.is_paused());
        assert_eq!(line.when(49), Some(149));
        assert_eq!(line.when(50), Some(250));
        assert_eq!(line.when(99), Some(299));
        assert_eq!(line.when(100), None);
        line.resume(400);
        assert_eq!(line.when(100), Some(400));
        assert!(!line.is_paused());
    }

    #[test]
    fn pausing_twice_is_pausing_once() {
        let mut line = Timeline::starting(0);
        line.pause(10);
        line.pause(20);
        line.resume(30);
        line.resume(40);
        assert_eq!(line.place(50), Some(30));
    }

    #[test]
    fn instants_and_the_clock_agree() {
        let instant = Instant::now();
        assert!(now().abs_diff(of(instant)) < SECOND / 10);
        assert!(
            (wall(now())
                - SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as f64)
                .abs()
                < 100.0
        );
    }
}
