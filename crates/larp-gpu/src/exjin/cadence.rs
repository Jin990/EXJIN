//! EXJIN Cadence — original presentation and latency separation analyzer
//! (GPL-3.0-or-later).
//!
//! Strictly separates **native rendered frames** from **generated** and
//! **displayed** frames so frame generation never hides real stuttering or
//! inflates latency estimates. Tracks interval uniformity (coefficient of
//! variation, jitter, tail ratios), suppresses extra GPU work when the GPU is
//! already saturated, and keeps experimental motion-prediction features off by
//! default.

/// One native render tick's presentation outcome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CadenceSample {
    /// Real wall-clock interval between consecutive native rendered frames (us).
    pub native_dt_us: u32,
    /// Number of displayed frames produced for this native frame (`1` = FG off, `2..=4` = FG).
    pub displayed_count: u8,
    /// Measured input-to-present latency (us), `None` if not instrumented.
    pub measured_latency_us: Option<u32>,
    /// Measured GPU execution/wait time for this native frame (us), `None` if unavailable.
    pub gpu_time_us: Option<u32>,
}

/// Experimental motion-prediction policy (kept strictly `Off` by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PredictionMode {
    #[default]
    Off,
    ExperimentalExtrapolation,
}

impl PredictionMode {
    /// Only enables experimental prediction when explicitly requested.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("experimental-extrapolation") => Self::ExperimentalExtrapolation,
            _ => Self::Off,
        }
    }
}

/// Summary separating native reality from FG-multiplied displayed output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CadenceReport {
    pub native_frames: usize,
    pub generated_frames: u64,
    pub displayed_frames: u64,
    pub native_fps: f64,
    /// Effective display rate (`native_fps * avg_multiplier`). Never used for latency.
    pub displayed_fps: f64,
    pub native_p50_us: u32,
    pub native_p95_us: u32,
    pub native_p99_us: u32,
    pub native_max_us: u32,
    /// Coefficient of variation (`stddev / mean`) for native intervals (`0.0` = perfectly uniform).
    pub interval_cv: f64,
    /// Median absolute delta between consecutive native frames (us).
    pub native_jitter_us: u32,
    /// Mean measured latency (us) when supplied; never inferred from `displayed_fps`.
    pub avg_measured_latency_us: Option<f64>,
    /// True when measured GPU work saturates >= 90% of the native frame interval.
    pub gpu_saturated: bool,
    /// Whether optional extra GPU presentation work (e.g. prediction) is allowed.
    pub allow_extra_gpu_work: bool,
}

/// Fixed-capacity tracker for native vs displayed cadence analysis.
pub struct CadenceTracker {
    samples: Vec<CadenceSample>,
    cap: usize,
    head: usize,
    len: usize,
    prediction_mode: PredictionMode,
}

impl CadenceTracker {
    pub fn new(capacity: usize, prediction_mode: PredictionMode) -> Self {
        let cap = capacity.clamp(1, 2_400);
        Self {
            samples: Vec::with_capacity(cap),
            cap,
            head: 0,
            len: 0,
            prediction_mode,
        }
    }

    pub fn push(&mut self, sample: CadenceSample) {
        if self.samples.len() < self.cap {
            self.samples.push(sample);
            self.len = self.samples.len();
            self.head = self.len % self.cap;
        } else {
            self.samples[self.head] = sample;
            self.head = (self.head + 1) % self.cap;
            self.len = self.cap;
        }
    }

    pub fn summarize(&self) -> CadenceReport {
        if self.len == 0 {
            return CadenceReport::default();
        }
        let start = if self.len == self.cap { self.head } else { 0 };
        let mut dts = Vec::with_capacity(self.len);
        let mut deltas = Vec::with_capacity(self.len.saturating_sub(1));
        let mut displayed_frames = 0u64;
        let mut generated_frames = 0u64;
        let mut sum_dt = 0u128;
        let mut lat_sum = 0u128;
        let mut lat_n = 0u64;
        let mut gpu_sum = 0u128;
        let mut gpu_n = 0u64;
        let mut prev: Option<u32> = None;

        for i in 0..self.len {
            let s = self.samples[(start + i) % self.cap];
            let disp = u64::from(s.displayed_count.max(1));
            displayed_frames = displayed_frames.saturating_add(disp);
            generated_frames = generated_frames.saturating_add(disp.saturating_sub(1));
            dts.push(s.native_dt_us);
            sum_dt = sum_dt.saturating_add(u128::from(s.native_dt_us));
            if let Some(p) = prev {
                deltas.push(s.native_dt_us.abs_diff(p));
            }
            prev = Some(s.native_dt_us);
            if let Some(l) = s.measured_latency_us {
                lat_sum = lat_sum.saturating_add(u128::from(l));
                lat_n += 1;
            }
            if let Some(g) = s.gpu_time_us {
                gpu_sum = gpu_sum.saturating_add(u128::from(g));
                gpu_n += 1;
            }
        }

        let n = self.len as f64;
        let mean = sum_dt as f64 / n;
        let var = dts
            .iter()
            .map(|&x| {
                let d = f64::from(x) - mean;
                d * d
            })
            .sum::<f64>()
            / n;
        let cv = if mean > 0.0 { var.sqrt() / mean } else { 0.0 };

        dts.sort_unstable();
        deltas.sort_unstable();

        let pct = |xs: &[u32], per_mille: usize| -> u32 {
            if xs.is_empty() {
                return 0;
            }
            let rank = (per_mille * xs.len()).div_ceil(1000);
            xs[rank.saturating_sub(1).min(xs.len() - 1)]
        };

        let native_fps = if mean > 0.0 { 1_000_000.0 / mean } else { 0.0 };
        let avg_mult = displayed_frames as f64 / n;
        let displayed_fps = native_fps * avg_mult;
        let gpu_saturated = if gpu_n > 0 && mean > 0.0 {
            (gpu_sum as f64 / gpu_n as f64) / mean >= 0.90
        } else {
            false
        };
        let allow_extra_gpu_work =
            self.prediction_mode == PredictionMode::ExperimentalExtrapolation && !gpu_saturated;

        CadenceReport {
            native_frames: self.len,
            generated_frames,
            displayed_frames,
            native_fps,
            displayed_fps,
            native_p50_us: pct(&dts, 500),
            native_p95_us: pct(&dts, 950),
            native_p99_us: pct(&dts, 990),
            native_max_us: *dts.last().unwrap_or(&0),
            interval_cv: cv,
            native_jitter_us: pct(&deltas, 500),
            avg_measured_latency_us: (lat_n > 0).then(|| lat_sum as f64 / lat_n as f64),
            gpu_saturated,
            allow_extra_gpu_work,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prediction_is_strictly_off_by_default() {
        for off in [None, Some(""), Some("0"), Some("on"), Some("1"), Some("auto")] {
            assert_eq!(PredictionMode::parse(off), PredictionMode::Off);
        }
        assert_eq!(
            PredictionMode::parse(Some("experimental-extrapolation")),
            PredictionMode::ExperimentalExtrapolation
        );
    }

    #[test]
    fn separates_native_and_displayed_fps_and_never_infers_latency() {
        let mut t = CadenceTracker::new(16, PredictionMode::Off);
        for _ in 0..10 {
            t.push(CadenceSample {
                native_dt_us: 50_000, // 20 native FPS
                displayed_count: 2,   // 40 displayed FPS with 2x FG
                measured_latency_us: None,
                gpu_time_us: Some(25_000),
            });
        }
        let r = t.summarize();
        assert_eq!(r.native_frames, 10);
        assert_eq!(r.generated_frames, 10);
        assert_eq!(r.displayed_frames, 20);
        assert!((r.native_fps - 20.0).abs() < 0.01);
        assert!((r.displayed_fps - 40.0).abs() < 0.01);
        assert_eq!(r.avg_measured_latency_us, None);
        assert_eq!(r.interval_cv, 0.0);
        assert!(!r.gpu_saturated);
        assert!(!r.allow_extra_gpu_work);
    }

    #[test]
    fn suppresses_extra_gpu_work_when_gpu_is_saturated() {
        let mut t = CadenceTracker::new(16, PredictionMode::ExperimentalExtrapolation);
        for _ in 0..10 {
            t.push(CadenceSample {
                native_dt_us: 50_000,
                displayed_count: 2,
                measured_latency_us: Some(92_000),
                gpu_time_us: Some(48_000), // 96% GPU saturation
            });
        }
        let r = t.summarize();
        assert!(r.gpu_saturated);
        assert!(!r.allow_extra_gpu_work);
        assert_eq!(r.avg_measured_latency_us, Some(92_000.0));
    }

    #[test]
    fn measures_uneven_intervals_with_cv_and_jitter() {
        let mut t = CadenceTracker::new(8, PredictionMode::Off);
        for dt in [33_000, 90_000, 35_000, 95_000] {
            t.push(CadenceSample { native_dt_us: dt, displayed_count: 1, ..Default::default() });
        }
        let r = t.summarize();
        assert!(r.interval_cv > 0.4);
        assert!(r.native_jitter_us >= 55_000);
        assert_eq!(r.native_max_us, 95_000);
    }

    #[test]
    fn gpu_timestamp_ring_resolves_only_signaled_fences_without_waiting() {
        let mut ring = GpuTimestampRing::new(4, 1_000_000_000); // 1 GHz = 1 ns/tick
        assert_eq!(ring.poll(10), None);

        ring.record(10, 1_000_000, 17_500_000); // 16.5 ms GPU exec
        ring.record(12, 20_000_000, 45_000_000); // 25.0 ms GPU exec
        // Fence 9 not reached yet -> nothing resolved, zero blocking.
        assert_eq!(ring.poll(9), None);
        assert_eq!(ring.pending_len(), 2);

        // Fence 11 signaled -> only submission 10 resolves.
        assert_eq!(ring.poll(11), Some(16_500));
        assert_eq!(ring.pending_len(), 1);
        assert_eq!(ring.poll(11), None);

        // Fence 12 signaled -> submission 12 resolves.
        assert_eq!(ring.poll(12), Some(25_000));
        assert_eq!(ring.pending_len(), 0);
        assert_eq!(ring.dropped_overflow(), 0);

        // Invalid/inverted ticks and zero frequency yield None cleanly (never fake 0).
        ring.record(13, 50_000, 40_000);
        assert_eq!(ring.poll(13), None);
        let mut disabled = GpuTimestampRing::new(4, 0);
        disabled.record(1, 0, 100);
        assert_eq!(disabled.poll(1), None);

        // Overflow drops oldest pending slot safely and counts it.
        for f in 1..=6u64 {
            ring.record(f, 0, 1_000_000);
        }
        assert_eq!(ring.dropped_overflow(), 2);
        assert_eq!(ring.pending_len(), 4);
    }
}

/// Fence-safe ring buffer for asynchronous GPU timestamp query pairs.
///
/// Stores `(submission_fence, start_tick, end_tick)` and resolves GPU execution
/// duration **only** once the existing submission fence has already signaled —
/// adding zero extra CPU/GPU synchronization or per-frame fence waits.
pub struct GpuTimestampRing {
    entries: std::collections::VecDeque<(u64, u64, u64)>,
    cap: usize,
    frequency_hz: u64,
    dropped_overflow: u64,
    last_exec_us: Option<u64>,
}

impl GpuTimestampRing {
    pub fn new(capacity: usize, frequency_hz: u64) -> Self {
        let cap = capacity.clamp(1, 64);
        Self {
            entries: std::collections::VecDeque::with_capacity(cap),
            cap,
            frequency_hz,
            dropped_overflow: 0,
            last_exec_us: None,
        }
    }

    /// Updates the queue timestamp frequency (Hz). `0` disables resolution safely.
    pub fn set_frequency_hz(&mut self, frequency_hz: u64) {
        self.frequency_hz = frequency_hz;
    }

    /// Records a timestamp query pair submitted on `fence`.
    pub fn record(&mut self, fence: u64, start_tick: u64, end_tick: u64) {
        if self.frequency_hz == 0 {
            return;
        }
        if self.entries.len() == self.cap {
            self.entries.pop_front();
            self.dropped_overflow = self.dropped_overflow.saturating_add(1);
        }
        self.entries.push_back((fence, start_tick, end_tick));
    }

    /// Non-blockingly resolves the next signaled entry (`completed_fence >= entry.fence`).
    /// Returns `None` if no entry has signaled, frequency is 0, or ticks are inverted.
    pub fn poll(&mut self, completed_fence: u64) -> Option<u64> {
        if self.frequency_hz == 0 {
            self.entries.clear();
            return None;
        }
        while let Some(&(fence, start, end)) = self.entries.front() {
            if fence > completed_fence {
                break;
            }
            self.entries.pop_front();
            if end >= start {
                let delta = end - start;
                let us = ((u128::from(delta) * 1_000_000) / u128::from(self.frequency_hz))
                    .min(u128::from(u64::MAX)) as u64;
                self.last_exec_us = Some(us);
                return Some(us);
            }
        }
        None
    }

    pub fn last_exec_us(&self) -> Option<u64> {
        self.last_exec_us
    }

    pub fn pending_len(&self) -> usize {
        self.entries.len()
    }

    pub fn dropped_overflow(&self) -> u64 {
        self.dropped_overflow
    }
}

/// Default per-queue command-list span capacity (~256 KiB per queue), sized for
/// 300-frame windows at 50+ command lists/frame before compaction is needed.
pub const DEFAULT_SPAN_CAP: usize = 16_384;

/// Result drained from [`GpuIntervalMerger`] at a disjoint Pulse window boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuSpanWindow {
    /// Merged non-overlapping command-list duration (ms/frame), `None` when
    /// unmeasured, `frames == 0`, `frequency_hz == 0`, or invalidated by a failed drain.
    pub busy_ms: Option<f64>,
    /// Total valid spans recorded in this window (before compaction).
    pub span_count: u64,
    /// Spans dropped because capacity remained full even after in-place compaction.
    pub overflow_drops: u64,
    /// Lowest frame number observed across spans in this window.
    pub min_frame: Option<u64>,
    /// Highest frame number observed across spans in this window.
    pub max_frame: Option<u64>,
    /// True when overflow occurred (or flagged externally for contention/stale drain).
    pub incomplete: bool,
}

/// Bounded per-queue interval merger that converts landed D3D12 command-list
/// timestamp spans `[start, end]` into approximate non-overlapping queue busy
/// milliseconds per frame — concurrent lists on the same queue are never
/// double-counted. Note: landed spans can complete 1-2 frames after submission.
pub struct GpuIntervalMerger {
    spans: Vec<(u64, u64)>,
    cap: usize,
    span_count: u64,
    overflow_drops: u64,
    min_frame: Option<u64>,
    max_frame: Option<u64>,
}

impl GpuIntervalMerger {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.clamp(16, 65_536);
        Self {
            spans: Vec::with_capacity(cap.min(512)),
            cap,
            span_count: 0,
            overflow_drops: 0,
            min_frame: None,
            max_frame: None,
        }
    }

    /// Merges overlapping intervals in-place to free slots before dropping any span.
    fn compact(&mut self) {
        if self.spans.len() <= 1 {
            return;
        }
        self.spans.sort_unstable_by_key(|&(s, _)| s);
        let mut write = 0usize;
        for read in 1..self.spans.len() {
            let (s, e) = self.spans[read];
            if s <= self.spans[write].1 {
                self.spans[write].1 = self.spans[write].1.max(e);
            } else {
                write += 1;
                self.spans[write] = (s, e);
            }
        }
        self.spans.truncate(write + 1);
    }

    /// Records a single landed GPU command-list span `(start_tick, end_tick)`
    /// without frame tagging. Inverted or zero-length intervals are ignored safely.
    pub fn push(&mut self, start_tick: u64, end_tick: u64) {
        self.push_at(start_tick, end_tick, 0);
    }

    /// Records a single landed GPU command-list span tagged with the observed `frame`
    /// (`0` = frame unknown). Compacts overlapping intervals before dropping any span.
    pub fn push_at(&mut self, start_tick: u64, end_tick: u64, frame: u64) {
        if end_tick <= start_tick {
            return;
        }
        if self.spans.len() >= self.cap {
            self.compact();
            if self.spans.len() >= self.cap {
                self.overflow_drops = self.overflow_drops.saturating_add(1);
                return;
            }
        }
        self.spans.push((start_tick, end_tick));
        self.span_count = self.span_count.saturating_add(1);
        if frame != 0 {
            self.min_frame = Some(self.min_frame.map_or(frame, |m| m.min(frame)));
            self.max_frame = Some(self.max_frame.map_or(frame, |m| m.max(frame)));
        }
    }

    /// Discards all accumulated spans (used after a failed drain lock so stale
    /// spans from an earlier window never bleed into a subsequent window).
    pub fn clear(&mut self) {
        self.spans.clear();
        self.span_count = 0;
        self.overflow_drops = 0;
        self.min_frame = None;
        self.max_frame = None;
    }

    pub fn note_dropped(&mut self) {
        self.overflow_drops = self.overflow_drops.saturating_add(1);
    }

    /// Drains all recorded spans, merges overlaps, and returns a [`GpuSpanWindow`].
    /// Returns `busy_ms: None` when no valid spans arrived or `frames`/`frequency_hz` is `0`.
    pub fn drain_window(&mut self, frames: u64, frequency_hz: u64) -> GpuSpanWindow {
        let span_count = self.span_count;
        let overflow_drops = self.overflow_drops;
        let min_frame = self.min_frame;
        let max_frame = self.max_frame;
        self.span_count = 0;
        self.overflow_drops = 0;
        self.min_frame = None;
        self.max_frame = None;
        if self.spans.is_empty() || frames == 0 || frequency_hz == 0 {
            self.spans.clear();
            return GpuSpanWindow {
                busy_ms: None,
                span_count,
                overflow_drops,
                min_frame,
                max_frame,
                incomplete: overflow_drops > 0,
            };
        }
        self.compact();
        let merged_ticks: u128 = self
            .spans
            .iter()
            .fold(0u128, |acc, &(s, e)| acc.saturating_add(u128::from(e - s)));
        self.spans.clear();
        let ms = (merged_ticks as f64 * 1_000.0) / (frequency_hz as f64 * frames as f64);
        GpuSpanWindow {
            busy_ms: Some(ms),
            span_count,
            overflow_drops,
            min_frame,
            max_frame,
            incomplete: overflow_drops > 0,
        }
    }

    /// Convenience wrapper returning `(busy_ms_per_frame, overflow_drops)`.
    pub fn drain_busy_ms(&mut self, frames: u64, frequency_hz: u64) -> (Option<f64>, u64) {
        let w = self.drain_window(frames, frequency_hz);
        (w.busy_ms, w.overflow_drops)
    }
}

#[cfg(test)]
mod merger_tests {
    use super::*;

    #[test]
    fn gpu_interval_merger_merges_overlaps_and_never_fabricates_zero() {
        let hz = 1_000_000_000; // 1 GHz = 1 ns/tick
        let mut m = GpuIntervalMerger::new(16);
        assert_eq!(m.drain_busy_ms(10, hz), (None, 0));

        // Inverted and zero-length spans ignored.
        m.push_at(500, 400, 5);
        m.push_at(300, 300, 6);
        assert_eq!(m.drain_window(1, hz), GpuSpanWindow::default());

        // Two overlapping lists [10..30] ms and [20..50] ms -> merged 40 ms,
        // plus disjoint [60..70] ms -> 50 ms total over 2 frames = 25.0 ms/frame.
        m.push_at(20_000_000, 50_000_000, 102);
        m.push_at(10_000_000, 30_000_000, 100);
        m.push_at(60_000_000, 70_000_000, 105);
        let w = m.drain_window(2, hz);
        assert_eq!(w.span_count, 3);
        assert_eq!(w.overflow_drops, 0);
        assert!(!w.incomplete);
        assert_eq!((w.min_frame, w.max_frame), (Some(100), Some(105)));
        assert!((w.busy_ms.unwrap() - 25.0).abs() < 0.001);

        // Zero frequency / zero frames yields None cleanly.
        m.push(0, 1_000_000);
        assert_eq!(m.drain_busy_ms(1, 0), (None, 0));
        m.push(0, 1_000_000);
        assert_eq!(m.drain_busy_ms(0, hz), (None, 0));
    }

    #[test]
    fn gpu_interval_merger_compacts_before_dropping_and_flags_overflow() {
        let hz = 1_000_000_000;
        let mut m = GpuIntervalMerger::new(16);
        // 32 overlapping spans compact down to 1 slot -> zero drops!
        for i in 0..32u64 {
            m.push_at(i * 10, i * 10 + 20, 1 + i);
        }
        let w = m.drain_window(1, hz);
        assert_eq!(w.overflow_drops, 0);
        assert!(!w.incomplete);
        assert_eq!(w.span_count, 32);
        assert_eq!((w.min_frame, w.max_frame), (Some(1), Some(32)));
        assert!(w.busy_ms.is_some());

        // 20 strictly disjoint spans against cap 16 -> 4 dropped, incomplete=true.
        for i in 0..20u64 {
            m.push_at(i * 10, i * 10 + 5, 50 + i);
        }
        let w = m.drain_window(1, hz);
        assert_eq!(w.overflow_drops, 4);
        assert!(w.incomplete);
        assert_eq!(w.span_count, 16);
        assert!(w.busy_ms.is_some());

        // Clear drops stale spans cleanly without leaking frame bounds.
        m.push_at(100, 200, 999);
        m.clear();
        assert_eq!(m.drain_window(1, hz), GpuSpanWindow::default());
    }
}
