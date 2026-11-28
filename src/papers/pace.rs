//! Per-host pacing for `zoo paper fetch`: a shared rate gate (at most one request per `gap`, across threads) and an
//! exponential backoff after HTTP 429/503 that only stops requests to that host. The logic takes `Instant`s so the
//! tests run without sleeping or a network.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::http::Reply;

/// Gives out request slots at least `gap` apart.
pub struct RateGate {
    gap: Duration,
    next: Option<Instant>,
}

impl RateGate {
    pub fn new(gap: Duration) -> Self {
        Self { gap, next: None }
    }

    /// Reserves the next slot and returns how long to wait for it.
    pub fn reserve(&mut self, now: Instant) -> Duration {
        let slot = self.next.map_or(now, |n| n.max(now));
        self.next = Some(slot + self.gap);
        slot - now
    }
}

/// Exponential backoff: `start`, doubling, capped at `max`. One window covers all threads.
pub struct Backoff {
    start: Duration,
    max: Duration,
    cur: Duration,
    until: Option<Instant>,
}

impl Backoff {
    pub fn new(start: Duration, max: Duration) -> Self {
        Self {
            start,
            max,
            cur: start,
            until: None,
        }
    }

    /// Time left of the current backoff window (zero when none).
    pub fn remaining(&self, now: Instant) -> Duration {
        self.until.map_or(Duration::ZERO, |u| u.saturating_duration_since(now))
    }

    /// A request got 429/503. Returns the delay when this opens a new window (the caller logs it once), `None`
    /// when a window is already open because another thread tripped first.
    pub fn trip(&mut self, now: Instant) -> Option<Duration> {
        if self.remaining(now) > Duration::ZERO {
            return None;
        }
        let delay = self.cur;
        self.until = Some(now + delay);
        self.cur = (self.cur * 2).min(self.max);
        Some(delay)
    }

    /// A request succeeded outside any window: the next trip starts from the beginning again.
    pub fn ok(&mut self, now: Instant) {
        if self.remaining(now) == Duration::ZERO {
            self.cur = self.start;
        }
    }
}

/// Consecutive 429/503 answers to one request before it counts as an error (about 25 min with 30 s .. 10 min).
const MAX_BUSY: u32 = 6;

/// One remote host: its rate gate and its backoff.
pub struct Host {
    name: &'static str,
    gate: Mutex<RateGate>,
    back: Mutex<Backoff>,
}

impl Host {
    pub fn new(name: &'static str, gap: Duration, start: Duration, max: Duration) -> Self {
        Self {
            name,
            gate: Mutex::new(RateGate::new(gap)),
            back: Mutex::new(Backoff::new(start, max)),
        }
    }

    /// Runs `f` once its slot comes and no backoff is open; on `Busy` backs off (logging once per window) and retries.
    pub fn request<T>(&self, f: impl Fn() -> Result<Reply<T>>) -> Result<Reply<T>> {
        for _ in 0..MAX_BUSY {
            loop {
                let wait = lock(&self.back).remaining(Instant::now());
                if wait.is_zero() {
                    break;
                }
                std::thread::sleep(wait);
            }
            let wait = lock(&self.gate).reserve(Instant::now());
            std::thread::sleep(wait);
            match f()? {
                Reply::Busy => {
                    if let Some(d) = lock(&self.back).trip(Instant::now()) {
                        eprintln!(
                            "paper fetch: {} answered 429/503, backing off {}s",
                            self.name,
                            d.as_secs()
                        );
                    }
                }
                r => {
                    lock(&self.back).ok(Instant::now());
                    return Ok(r);
                }
            }
        }
        bail!("{} kept answering 429/503", self.name)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn gate_spaces_slots_and_lets_idle_time_count() {
        let t0 = Instant::now();
        let mut g = RateGate::new(S * 3);
        assert_eq!(g.reserve(t0), Duration::ZERO);
        assert_eq!(g.reserve(t0), S * 3);
        assert_eq!(g.reserve(t0 + S), S * 5); // two reserved slots ahead
        assert_eq!(g.reserve(t0 + S * 60), Duration::ZERO);
    }

    #[test]
    fn n_per_second_means_gap_of_one_nth() {
        let t0 = Instant::now();
        let mut g = RateGate::new(Duration::from_millis(1000 / 4));
        let waits: Vec<_> = (0..5).map(|_| g.reserve(t0).as_millis()).collect();
        assert_eq!(waits, [0, 250, 500, 750, 1000]);
    }

    #[test]
    fn backoff_doubles_to_the_cap_and_resets_after_success() {
        let t0 = Instant::now();
        let mut b = Backoff::new(S * 30, S * 600);
        let mut now = t0;
        let mut delays = Vec::new();
        for _ in 0..7 {
            let d = b.trip(now).map(|d| d.as_secs());
            delays.push(d);
            assert_eq!(b.trip(now), None, "second thread in the same window logs nothing");
            now += S * 700; // window over
        }
        assert_eq!(
            delays,
            [
                Some(30),
                Some(60),
                Some(120),
                Some(240),
                Some(480),
                Some(600),
                Some(600)
            ]
        );
        b.ok(now);
        assert_eq!(b.trip(now), Some(S * 30));
        assert_eq!(b.remaining(now + S * 10), S * 20);
        b.ok(now + S * 10); // inside the window: no reset yet
        assert_eq!(b.remaining(now + S * 31), Duration::ZERO);
    }

    #[test]
    fn host_retries_busy_with_growing_backoff_then_succeeds() -> Result<()> {
        let h = Host::new(
            "mock",
            Duration::ZERO,
            Duration::from_millis(2),
            Duration::from_millis(8),
        );
        let calls = Cell::new(0);
        let r = h.request(|| {
            calls.set(calls.get() + 1);
            Ok(if calls.get() < 3 { Reply::Busy } else { Reply::Body(7) })
        })?;
        assert!(matches!(r, Reply::Body(7)));
        assert_eq!(calls.get(), 3);
        // a success outside the window resets the delay
        assert_eq!(lock(&h.back).cur, Duration::from_millis(2));
        Ok(())
    }

    #[test]
    fn host_gives_up_after_repeated_busy() {
        let h = Host::new(
            "mock",
            Duration::ZERO,
            Duration::from_millis(1),
            Duration::from_millis(2),
        );
        let calls = Cell::new(0);
        let r: Result<Reply<u8>> = h.request(|| {
            calls.set(calls.get() + 1);
            Ok(Reply::Busy)
        });
        assert!(r.is_err());
        assert_eq!(calls.get(), MAX_BUSY);
    }

    #[test]
    fn not_found_is_an_answer_not_a_backoff() -> Result<()> {
        let h = Host::new("mock", Duration::ZERO, S, S);
        assert!(matches!(h.request(|| Ok(Reply::<u8>::NotFound))?, Reply::NotFound));
        Ok(())
    }
}
