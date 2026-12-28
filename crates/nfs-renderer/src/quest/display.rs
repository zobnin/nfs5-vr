//! Device display modes and the single timeline shared by the scene and both eyes.
#[cfg(any(test, target_os = "android"))]
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuestDisplay {
    /// Zero selects the panel resolution, or the runtime recommendation if unknown.
    pub size: (u32, u32),
    /// Zero leaves the display rate to the runtime.
    pub hz: u32,
    pub fps: bool,
}

#[derive(Debug)]
pub struct QuestModes {
    pub sizes: Vec<(u32, u32)>,
    pub native: (u32, u32),
    pub recommended: (u32, u32),
    pub rates: Vec<u32>,
}

impl QuestModes {
    pub fn new(model: &str, recommended: (u32, u32), max: (u32, u32), rates: &[f32]) -> Self {
        let panel = match model {
            "Quest 3" | "Meta Quest 3" => (2064, 2208),
            "Quest 3S" | "Meta Quest 3S" => (1832, 1920),
            _ => recommended,
        };
        let valid = |&(w, h): &(u32, u32)| w <= max.0 && h <= max.1;
        let native = if valid(&panel) { panel } else { recommended };
        let scaled = |percent| (recommended.0 * percent / 100u32, recommended.1 * percent / 100u32);
        let mut sizes = vec![scaled(80), recommended, scaled(110), native];
        sizes.retain(valid);
        sizes.sort_unstable();
        sizes.dedup();
        let mut rates = rates.iter().map(|v| v.round() as u32).collect::<Vec<_>>();
        rates.push(0);
        rates.sort_unstable();
        rates.dedup();
        Self {
            sizes,
            native,
            recommended,
            rates,
        }
    }

    pub fn resolve(&self, mut want: QuestDisplay) -> QuestDisplay {
        if !self.sizes.contains(&want.size) {
            want.size = self.native;
        }
        if !self.rates.contains(&want.hz) {
            want.hz = 0;
        }
        want
    }
}

/// Keep a successful request distinct from a failed reset to Auto. The
/// runtime can switch rates asynchronously, so an immediate readback alone
/// cannot invalidate a successful request.
#[cfg(any(test, target_os = "android"))]
#[derive(Default, Debug, PartialEq)]
pub(crate) enum Rate {
    #[default]
    Unknown,
    Accepted(u32),
    Unavailable,
}

#[cfg(any(test, target_os = "android"))]
impl Rate {
    pub fn apply(&mut self, wanted: u32, mut request: impl FnMut(u32) -> bool, current: impl FnOnce() -> Option<u32>) -> u32 {
        if *self == Self::Accepted(wanted) || (*self == Self::Unavailable && wanted == 0) {
            return wanted;
        }
        if request(wanted) {
            *self = Self::Accepted(wanted);
            return wanted;
        }
        // A rejected request leaves the previous mode in effect. At
        // startup no choice has been accepted yet, so explicitly try Auto.
        if let Self::Accepted(previous) = *self {
            return previous;
        }
        if wanted != 0 && request(0) {
            *self = Self::Accepted(0);
            return 0;
        }
        if let Some(actual) = current() {
            *self = Self::Accepted(actual);
            return actual;
        }
        // No usable readback. Retry on refocus or a different user choice,
        // rather than issuing a failing request every frame.
        *self = Self::Unavailable;
        0
    }
}

#[cfg(any(test, target_os = "android"))]
impl QuestDisplay {
    pub(crate) fn confirm_size(&mut self, native: (u32, u32), actual: (u32, u32)) {
        // Preserve the default sentinel when native allocation succeeded.
        if self.size != (0, 0) || actual != native {
            self.size = actual;
        }
    }
}

/// Physics still advances in exact 1/64 s steps. Use the same predicted time as
/// locate_views, independent of how early or late the CPU returns from xrWaitFrame.
#[cfg(any(test, target_os = "android"))]
#[derive(Default)]
pub(crate) struct FrameClock {
    last: Option<i64>,
    pub delta: Duration,
    start: Option<Instant>,
    count: u32,
    pub fps: Option<u32>,
    period: i64,
    skipped: u32,
    elapsed: Duration,
}

#[cfg(any(test, target_os = "android"))]
impl FrameClock {
    pub fn begin(&mut self, display: i64, period: i64) {
        let gap = self.last.and_then(|prev| display.checked_sub(prev));
        if let Some(dt @ 1..=250_000_000) = gap {
            self.delta = Duration::from_nanos(dt as u64);
            if period > 0 {
                self.skipped += ((dt + period / 2) / period).saturating_sub(1).max(0) as u32;
            }
            self.elapsed += self.delta;
        } else {
            // A new session, lost tracking or suspend must not produce a catch-up burst.
            *self = Self::default();
        }
        self.last = Some(display);
        self.period = period;
    }

    // Count successful xrEndFrame calls, never individual eyes or empty submissions.
    pub fn submitted(&mut self, now: Instant) {
        let Some(start) = self.start else {
            self.start = Some(now);
            self.elapsed = Duration::ZERO;
            return;
        };
        self.count += 1;
        let span = now.duration_since(start);
        if span >= Duration::from_secs(1) {
            let fps = self.count as f64 / span.as_secs_f64();
            self.fps = Some(fps.round() as u32);
            tracing::info!(
                fps = self.fps.unwrap(),
                display_period_ns = self.period,
                frames = self.count,
                skipped = self.skipped,
                xr_ms = self.elapsed.as_millis() as u64,
                wall_ms = span.as_millis() as u64,
                "Quest frame timing"
            );
            self.start = Some(now);
            self.elapsed = Duration::ZERO;
            self.count = 0;
            self.skipped = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_modes_keep_confirmed_values_and_allow_retry() {
        let native = (2064, 2208);
        let actual = (1680, 1760);
        let mut config = QuestDisplay::default();
        config.confirm_size(native, native);
        assert_eq!(config.size, (0, 0));
        config.confirm_size(native, actual);
        assert_eq!(config.size, actual);
        config.size = native;
        config.confirm_size(native, actual);
        assert_eq!(config.size, actual);
        let mut rate = Rate::default();
        let mut calls = Vec::new();
        assert_eq!(rate.apply(120, |hz| { calls.push(hz); hz == 0 }, || None), 0);
        assert_eq!(calls, [120, 0]);
        assert_eq!(rate.apply(90, |_| true, || None), 90);
        assert_eq!(rate.apply(120, |_| false, || None), 90);
        assert_eq!(rate.apply(120, |_| true, || None), 120);
        assert_eq!(rate.apply(0, |_| false, || None), 120);
        let mut rate = Rate::default();
        assert_eq!(rate.apply(120, |_| false, || Some(72)), 72);
        let mut rate = Rate::default();
        assert_eq!(rate.apply(120, |_| false, || None), 0);
        assert_eq!(rate, Rate::Unavailable);
        assert_eq!(rate.apply(0, |_| panic!("retry every frame"), || None), 0);
        assert_eq!(rate.apply(90, |_| true, || None), 90);
    }

    #[test]
    fn native_sizes_and_only_available_rates() {
        let modes = QuestModes::new("Quest 3", (1680, 1760), (4096, 4096), &[90., 72., 90., 120.]);
        assert_eq!(modes.rates, [0, 72, 90, 120]);
        assert_eq!(modes.resolve(QuestDisplay::default()).size, (2064, 2208));
        let wanted = QuestDisplay {
            size: (1680, 1760),
            hz: 90,
            fps: true,
        };
        assert_eq!(modes.resolve(wanted), wanted);
        let other = QuestModes::new("Quest 3S", (1680, 1760), (2048, 2048), &[]);
        assert_eq!(other.native, (1832, 1920));
        assert_eq!(other.resolve(wanted).hz, 0);
        let limited = QuestModes::new("Quest 3", (1680, 1760), (1800, 1900), &[]);
        assert_eq!(limited.native, (1680, 1760));
        assert_eq!(limited.sizes, [(1344, 1408), (1680, 1760)]);
    }

    #[test]
    fn same_world_time_at_different_rates_and_missed_frames() {
        let mut clock = FrameClock::default();
        let mut predicted = 0;
        let mut world = Duration::ZERO;
        clock.begin(0, 0);
        for hz in [72, 80, 90, 120, 72] {
            let start = predicted;
            for i in 1..=hz {
                if i == 10 || i == 11 {
                    continue;
                }
                predicted = start + i * 1_000_000_000 / hz;
                clock.begin(predicted, 1_000_000_000 / hz);
                world += clock.delta;
                assert_eq!(world.as_nanos(), predicted as u128);
            }
        }
        assert_eq!(world.as_nanos() / 15_625_000, 320);
        assert_eq!(clock.skipped, 10);
        clock.begin(predicted + 4_000_000_000, 13_888_889);
        assert_eq!(clock.delta, Duration::ZERO);
        clock.begin(0, 13_888_889);
        assert_eq!(clock.delta, Duration::ZERO);
    }

    #[test]
    fn submitted_pairs_are_measured_independently_of_the_requested_rate() {
        let mut clock = FrameClock::default();
        let now = Instant::now();
        for f in 0..=45 {
            clock.begin(f * 1_000_000_000 / 45, 11_111_111);
            clock.submitted(now + Duration::from_nanos(f as u64 * 1_000_000_000 / 45));
        }
        assert_eq!(clock.fps, Some(45));
        assert_eq!(clock.delta, Duration::from_nanos(22_222_223));
    }
}
