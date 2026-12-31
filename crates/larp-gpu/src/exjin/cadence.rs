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
    /// Distinct non-zero engine frame numbers actually represented by landed spans.
    pub measured_frames: u64,
    /// Distinct non-zero engine frame numbers falling strictly within the expected Pulse window.
    pub in_window_frames: u64,
    /// Frame-tagged spans whose recording frame fell outside the expected Pulse window.
    pub out_of_window_spans: u64,
    /// Spans dropped because capacity remained full.
    pub overflow_drops: u64,
    /// Lowest frame number observed across spans in this window.
    pub min_frame: Option<u64>,
    /// Highest frame number observed across spans in this window.
    pub max_frame: Option<u64>,
    /// True when overflow, contention, stale drain, or out-of-window alignment occurred.
    pub incomplete: bool,
}

/// Raw span buffer swapped out of a lock in O(1) so sorting and compaction
/// execute completely off every mutex.
#[derive(Default)]
pub struct RawSpanBatch {
    pub spans: Vec<(u64, u64)>,
    pub frames: Vec<u64>,
    pub span_count: u64,
    pub overflow_drops: u64,
    pub min_frame: Option<u64>,
    pub max_frame: Option<u64>,
}

/// Bounded per-queue interval merger that converts landed D3D12 command-list
/// timestamp spans `[start, end]` into approximate non-overlapping queue busy
/// milliseconds per frame — concurrent lists on the same queue are never
/// double-counted. Note: landed spans can complete 1-2 frames after submission.
pub struct GpuIntervalMerger {
    spans: Vec<(u64, u64)>,
    frames: Vec<u64>,
    cap: usize,
    epoch: u64,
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
            frames: Vec::with_capacity(cap.min(512)),
            cap,
            epoch: 0,
            span_count: 0,
            overflow_drops: 0,
            min_frame: None,
            max_frame: None,
        }
    }

    /// Records a single landed GPU command-list span `(start_tick, end_tick)`
    /// without frame tagging. Inverted or zero-length intervals are ignored safely.
    pub fn push(&mut self, start_tick: u64, end_tick: u64) {
        self.push_at(start_tick, end_tick, 0);
    }

    /// Records a single landed GPU command-list span tagged with the observed `frame`
    /// (`0` = frame unknown). Strictly O(1) — never sorts or compacts under lock;
    /// excess spans past `cap` increment `overflow_drops` immediately.
    pub fn push_at(&mut self, start_tick: u64, end_tick: u64, frame: u64) {
        if end_tick <= start_tick {
            return;
        }
        if self.spans.len() >= self.cap {
            self.overflow_drops = self.overflow_drops.saturating_add(1);
            return;
        }
        self.spans.push((start_tick, end_tick));
        self.span_count = self.span_count.saturating_add(1);
        if frame != 0 {
            self.frames.push(frame);
            self.min_frame = Some(self.min_frame.map_or(frame, |m| m.min(frame)));
            self.max_frame = Some(self.max_frame.map_or(frame, |m| m.max(frame)));
        }
    }

    /// Discards all accumulated spans (used after a failed drain lock so stale
    /// spans from an earlier window never bleed into a subsequent window).
    pub fn clear(&mut self) {
        self.spans.clear();
        self.frames.clear();
        self.span_count = 0;
        self.overflow_drops = 0;
        self.min_frame = None;
        self.max_frame = None;
    }

    /// Swaps out raw span and frame-tag buffers in O(1) with caller-owned recycle buffers
    /// (zero sorting, zero repeated heap reallocation). Pass to [`merge_raw_batch`] off-lock.
    pub fn take_raw(
        &mut self,
        recycle_spans: &mut Vec<(u64, u64)>,
        recycle_frames: &mut Vec<u64>,
    ) -> RawSpanBatch {
        recycle_spans.clear();
        recycle_frames.clear();
        std::mem::swap(&mut self.spans, recycle_spans);
        std::mem::swap(&mut self.frames, recycle_frames);
        let batch = RawSpanBatch {
            spans: std::mem::take(recycle_spans),
            frames: std::mem::take(recycle_frames),
            span_count: self.span_count,
            overflow_drops: self.overflow_drops,
            min_frame: self.min_frame,
            max_frame: self.max_frame,
        };
        self.span_count = 0;
        self.overflow_drops = 0;
        self.min_frame = None;
        self.max_frame = None;
        batch
    }

    /// Returns drained buffer backing allocations to this merger if empty.
    pub fn restore_buf(&mut self, mut spans: Vec<(u64, u64)>, mut frames: Vec<u64>) {
        spans.clear();
        frames.clear();
        if self.spans.is_empty() && spans.capacity() > self.spans.capacity() {
            self.spans = spans;
        }
        if self.frames.is_empty() && frames.capacity() > self.frames.capacity() {
            self.frames = frames;
        }
    }

    pub fn note_dropped(&mut self) {
        self.overflow_drops = self.overflow_drops.saturating_add(1);
    }

    /// Drains all recorded spans, merges overlaps, and returns a [`GpuSpanWindow`].
    /// Returns `busy_ms: None` when no valid spans arrived or `frames`/`frequency_hz` is `0`.
    pub fn drain_window(&mut self, frames: u64, frequency_hz: u64) -> GpuSpanWindow {
        let mut scratch_s = Vec::new();
        let mut scratch_f = Vec::new();
        let batch = self.take_raw(&mut scratch_s, &mut scratch_f);
        let (window, rs, rf) = merge_raw_batch_reuse(batch, frames, frequency_hz, None);
        self.restore_buf(rs, rf);
        window
    }

    /// Convenience wrapper returning `(busy_ms_per_frame, overflow_drops)`.
    pub fn drain_busy_ms(&mut self, frames: u64, frequency_hz: u64) -> (Option<f64>, u64) {
        let w = self.drain_window(frames, frequency_hz);
        (w.busy_ms, w.overflow_drops)
    }
}

fn compact_spans(spans: &mut Vec<(u64, u64)>) {
    if spans.len() <= 1 {
        return;
    }
    spans.sort_unstable_by_key(|&(s, _)| s);
    let mut write = 0usize;
    for read in 1..spans.len() {
        let (s, e) = spans[read];
        if s <= spans[write].1 {
            spans[write].1 = spans[write].1.max(e);
        } else {
            write += 1;
            spans[write] = (s, e);
        }
    }
    spans.truncate(write + 1);
}

/// Pure off-lock interval merger for a [`RawSpanBatch`].
pub fn merge_raw_batch(batch: RawSpanBatch, frames: u64, frequency_hz: u64) -> GpuSpanWindow {
    merge_raw_batch_reuse(batch, frames, frequency_hz, None).0
}

fn count_distinct_and_aligned(
    frames: &mut Vec<u64>,
    expected_window: Option<(u64, u64)>,
) -> (u64, u64, u64) {
    if frames.is_empty() {
        return (0, 0, 0);
    }
    let out_of_window_spans = match expected_window {
        Some((start, end)) if start <= end && end > 0 => {
            frames.iter().filter(|&&f| f < start || f > end).count() as u64
        }
        _ => 0,
    };
    frames.sort_unstable();
    frames.dedup();
    let measured_frames = frames.len() as u64;
    let in_window_frames = match expected_window {
        Some((start, end)) if start <= end && end > 0 => {
            frames.iter().filter(|&&f| f >= start && f <= end).count() as u64
        }
        _ => measured_frames,
    };
    (measured_frames, in_window_frames, out_of_window_spans)
}

fn merge_raw_batch_reuse(
    mut batch: RawSpanBatch,
    frames: u64,
    frequency_hz: u64,
    expected_window: Option<(u64, u64)>,
) -> (GpuSpanWindow, Vec<(u64, u64)>, Vec<u64>) {
    let untagged_spans = batch.span_count.saturating_sub(batch.frames.len() as u64);
    let (measured_frames, in_window_frames, out_of_window_spans) =
        count_distinct_and_aligned(&mut batch.frames, expected_window);
    batch.frames.clear();
    // An aligned Pulse window cannot represent GPU busy time if spans were
    // lost, untagged or collected for a different frame window. Preserve counts
    // for diagnosis, but skip the expensive interval sort on rejected windows.
    let incomplete = batch.overflow_drops > 0 || out_of_window_spans > 0
        || (expected_window.is_some() && untagged_spans > 0);
    if batch.spans.is_empty() || frames == 0 || frequency_hz == 0
        || (expected_window.is_some() && incomplete)
    {
        batch.spans.clear();
        return (
            GpuSpanWindow {
                busy_ms: None,
                span_count: batch.span_count,
                measured_frames,
                in_window_frames,
                out_of_window_spans,
                overflow_drops: batch.overflow_drops,
                min_frame: batch.min_frame,
                max_frame: batch.max_frame,
                incomplete,
            },
            batch.spans,
            batch.frames,
        );
    }
    compact_spans(&mut batch.spans);
    let merged_ticks: u128 = batch
        .spans
        .iter()
        .fold(0u128, |acc, &(s, e)| acc.saturating_add(u128::from(e - s)));
    let ms = (merged_ticks as f64 * 1_000.0) / (frequency_hz as f64 * frames as f64);
    batch.spans.clear();
    (
        GpuSpanWindow {
            busy_ms: Some(ms),
            span_count: batch.span_count,
            measured_frames,
            in_window_frames,
            out_of_window_spans,
            overflow_drops: batch.overflow_drops,
            min_frame: batch.min_frame,
            max_frame: batch.max_frame,
            incomplete,
        },
        batch.spans,
        batch.frames,
    )
}

/// Epoch-stamped double-buffered GPU span queue:
/// - Producers load `active_epoch`, try-lock `slots[epoch & 1]`, **verify
///   `guard.epoch == epoch`**, and append in O(1) (never sorting/compacting under lock).
///   If the consumer flipped epochs while a producer was paused or swapping the slot,
///   the producer retries the latest active epoch once (bounded, non-blocking) and
///   otherwise increments `contention_drops` lock-free.
/// - Consumer drains serialize via non-blocking `drain_lock.try_lock()`, stamp (and
///   clear if stale) the incoming slot **before** publishing `active_epoch`, swap out
///   the drained slot's `Vec`s using recycled buffers, drop every lock, and sort/merge
///   strictly off-lock. Per-slot `stale_mask` bits remain set until each slot is
///   actually locked and cleared.
pub struct DoubleBufferedSpanQueue {
    active_epoch: std::sync::atomic::AtomicU64,
    slots: [std::sync::Mutex<GpuIntervalMerger>; 2],
    recycle: std::sync::Mutex<(Vec<(u64, u64)>, Vec<u64>)>,
    drain_lock: std::sync::Mutex<()>,
    contention_drops: std::sync::atomic::AtomicU64,
    stale_mask: std::sync::atomic::AtomicU8,
}

impl DoubleBufferedSpanQueue {
    pub fn new(capacity_per_slot: usize) -> Self {
        let mut s0 = GpuIntervalMerger::new(capacity_per_slot);
        let mut s1 = GpuIntervalMerger::new(capacity_per_slot);
        s0.epoch = 0;
        s1.epoch = 1;
        Self {
            active_epoch: std::sync::atomic::AtomicU64::new(0),
            slots: [std::sync::Mutex::new(s0), std::sync::Mutex::new(s1)],
            recycle: std::sync::Mutex::new((Vec::new(), Vec::new())),
            drain_lock: std::sync::Mutex::new(()),
            contention_drops: std::sync::atomic::AtomicU64::new(0),
            stale_mask: std::sync::atomic::AtomicU8::new(0),
        }
    }

    /// Appends one span into the current epoch's slot without blocking or sorting.
    /// Contention drops are counted lock-free.
    pub fn push_at(&self, start_tick: u64, end_tick: u64, frame: u64) {
        use std::sync::atomic::Ordering;
        let epoch = self.active_epoch.load(Ordering::Acquire);
        self.push_for_epoch(epoch, start_tick, end_tick, frame, true);
    }

    /// Internal epoch-checked append (exposed to deterministic unit tests to simulate
    /// a producer paused across a consumer epoch flip).
    fn push_for_epoch(&self, epoch: u64, start_tick: u64, end_tick: u64, frame: u64, allow_retry: bool) {
        use std::sync::atomic::Ordering;
        let idx = (epoch & 1) as usize;
        if let Ok(mut guard) = self.slots[idx].try_lock() {
            if guard.epoch == epoch {
                guard.push_at(start_tick, end_tick, frame);
                return;
            }
            drop(guard);
        }
        // Retry once if the consumer flipped epochs while we paused or held the slot.
        if allow_retry {
            let latest = self.active_epoch.load(Ordering::Acquire);
            if latest != epoch {
                self.push_for_epoch(latest, start_tick, end_tick, frame, false);
                return;
            }
        }
        self.contention_drops.fetch_add(1, Ordering::Relaxed);
    }

    /// Advances the active epoch after stamping the incoming slot, swaps out the
    /// previous epoch's raw spans using a recycled buffer, and merges off-lock.
    pub fn drain_window(&self, frames: u64, frequency_hz: u64) -> (GpuSpanWindow, u64) {
        self.drain_window_aligned(frames, frequency_hz, None)
    }

    /// Window-aligned variant that verifies frame tags against `[start, end]` and
    /// flags mismatched windows `incomplete = true`.
    pub fn drain_window_aligned(
        &self,
        frames: u64,
        frequency_hz: u64,
        expected_window: Option<(u64, u64)>,
    ) -> (GpuSpanWindow, u64) {
        use std::sync::atomic::Ordering;
        let Ok(_drain_guard) = self.drain_lock.try_lock() else {
            return (
                GpuSpanWindow { incomplete: true, ..GpuSpanWindow::default() },
                0,
            );
        };

        let old_epoch = self.active_epoch.load(Ordering::Acquire);
        let new_epoch = old_epoch.wrapping_add(1);
        let old_idx = (old_epoch & 1) as usize;
        let new_idx = (new_epoch & 1) as usize;
        let old_bit = 1u8 << old_idx;
        let new_bit = 1u8 << new_idx;

        // 1. Acquire and stamp the incoming slot BEFORE publishing `new_epoch`.
        //    If stamping fails, leave `active_epoch` at `old_epoch` so producers
        //    continue cleanly without hitting an unstamped slot.
        let mut next_guard = None;
        for attempt in 0..8 {
            if let Ok(guard) = self.slots[new_idx].try_lock() {
                next_guard = Some(guard);
                break;
            }
            if attempt < 7 {
                std::thread::yield_now();
            }
        }
        let Some(mut next_guard) = next_guard else {
            self.stale_mask.fetch_or(old_bit | new_bit, Ordering::Release);
            let contention = self.contention_drops.swap(0, Ordering::Relaxed);
            return (
                GpuSpanWindow { incomplete: true, ..GpuSpanWindow::default() },
                contention,
            );
        };

        let mut recovered_stale = false;
        if self.stale_mask.load(Ordering::Acquire) & new_bit != 0 {
            next_guard.clear();
            self.stale_mask.fetch_and(!new_bit, Ordering::AcqRel);
            recovered_stale = true;
        }
        next_guard.epoch = new_epoch;
        // Publish `new_epoch` while holding `next_guard` so there is zero unstamped gap.
        self.active_epoch.store(new_epoch, Ordering::Release);
        drop(next_guard);

        // 2. Acquire and drain the previous slot (bounded retries).
        let mut acquired = None;
        for attempt in 0..8 {
            if let Ok(guard) = self.slots[old_idx].try_lock() {
                acquired = Some(guard);
                break;
            }
            if attempt < 7 {
                std::thread::yield_now();
            }
        }
        let contention = self.contention_drops.swap(0, Ordering::Relaxed);
        let Some(mut guard) = acquired else {
            // Keep `old_bit` set until `old_idx` is actually locked and cleared.
            self.stale_mask.fetch_or(old_bit, Ordering::Release);
            return (
                GpuSpanWindow { incomplete: true, ..GpuSpanWindow::default() },
                contention,
            );
        };

        if self.stale_mask.load(Ordering::Acquire) & old_bit != 0 {
            guard.clear();
            guard.epoch = new_epoch.wrapping_add(1);
            self.stale_mask.fetch_and(!old_bit, Ordering::AcqRel);
            return (
                GpuSpanWindow { incomplete: true, ..GpuSpanWindow::default() },
                contention,
            );
        }

        let mut recycle = self
            .recycle
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (ref mut rs, ref mut rf) = *recycle;
        let batch = guard.take_raw(rs, rf);
        // Mark drained slot with next future epoch so any late producer with `old_epoch` refuses it.
        guard.epoch = new_epoch.wrapping_add(1);
        drop(guard);
        let (mut window, returned_spans, returned_frames) =
            merge_raw_batch_reuse(batch, frames, frequency_hz, expected_window);
        *recycle = (returned_spans, returned_frames);
        drop(recycle);
        if contention > 0 || recovered_stale {
            window.incomplete = true;
        }
        (window, contention)
    }

    #[cfg(test)]
    fn current_epoch(&self) -> u64 {
        self.active_epoch.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(test)]
    fn stale_bits(&self) -> u8 {
        self.stale_mask.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(test)]
    fn lock_slot(&self, slot: usize) -> std::sync::MutexGuard<'_, GpuIntervalMerger> {
        self.slots[slot & 1].lock().unwrap()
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
        assert_eq!(w.measured_frames, 3);
        assert_eq!(w.overflow_drops, 0);
        assert!(!w.incomplete);
        assert_eq!((w.min_frame, w.max_frame), (Some(100), Some(105)));
        assert!((w.busy_ms.unwrap() - 25.0).abs() < 0.001);

        // Sparse frames 10 and 300 with duplicate frame 10 -> measured_frames=2 (never 291!).
        m.push_at(0, 1_000_000, 10);
        m.push_at(1_000_000, 2_000_000, 10);
        m.push_at(2_000_000, 3_000_000, 300);
        let sparse = m.drain_window(300, hz);
        assert_eq!(sparse.span_count, 3);
        assert_eq!(sparse.measured_frames, 2);
        assert_eq!((sparse.min_frame, sparse.max_frame), (Some(10), Some(300)));

        // Zero frequency / zero frames yields None cleanly.
        m.push(0, 1_000_000);
        assert_eq!(m.drain_busy_ms(1, 0), (None, 0));
        m.push(0, 1_000_000);
        assert_eq!(m.drain_busy_ms(0, hz), (None, 0));
    }

    #[test]
    fn gpu_interval_merger_overflow_is_o1_drop_without_sorting_under_lock() {
        let hz = 1_000_000_000;
        let mut m = GpuIntervalMerger::new(16);
        // Even overlapping spans past cap drop immediately in O(1) — zero sorting under lock.
        for i in 0..20u64 {
            m.push_at(i * 10, i * 10 + 20, 1 + i);
        }
        let w = m.drain_window(1, hz);
        assert_eq!(w.overflow_drops, 4);
        assert!(w.incomplete);
        assert_eq!(w.span_count, 16);
        assert_eq!(w.measured_frames, 16);
        assert!(w.busy_ms.is_some());

        // Clear drops stale spans cleanly without leaking frame bounds.
        m.push_at(100, 200, 999);
        m.clear();
        assert_eq!(m.drain_window(1, hz), GpuSpanWindow::default());
    }

    #[test]
    fn double_buffered_span_queue_epoch_blocks_post_flip_contamination() {
        let hz = 1_000_000_000;
        let q = DoubleBufferedSpanQueue::new(64);
        // Producer reads epoch 0 before pausing.
        let paused_epoch = q.current_epoch();
        q.push_at(10_000_000, 30_000_000, 10);

        // Consumer flips epoch 0 -> 1 and drains slot 0 (now stamped epoch 2).
        let (w1, d1) = q.drain_window(1, hz);
        assert_eq!(d1, 0);
        assert!(!w1.incomplete);
        assert!((w1.busy_ms.unwrap() - 20.0).abs() < 0.001);

        // Paused producer wakes with stale epoch 0 and MUST NOT write into slot 0 (epoch 2).
        q.push_for_epoch(paused_epoch, 99_000_000, 199_000_000, 999, false);
        let (w2, d2) = q.drain_window(1, hz);
        assert_eq!(w2.span_count, 0);
        assert_eq!(w2.busy_ms, None);
        assert_eq!(d2, 1);
        assert!(w2.incomplete);

        // Following window reuses the buffer cleanly with zero stale contamination.
        q.push_at(0, 15_000_000, 40);
        let (w3, d3) = q.drain_window(1, hz);
        assert_eq!(d3, 0);
        assert!(!w3.incomplete);
        assert!((w3.busy_ms.unwrap() - 15.0).abs() < 0.001);
        assert!(q.recycle.lock().unwrap().0.capacity() >= 1);
    }

    #[test]
    fn double_buffered_span_queue_failed_stamp_keeps_epoch_and_clears_stale_per_slot() {
        let hz = 1_000_000_000;
        let q = DoubleBufferedSpanQueue::new(64);
        q.push_at(10_000_000, 20_000_000, 1);

        // Hold incoming slot 1: drain MUST NOT flip active_epoch away from 0,
        // and must mark both slots stale until each is actually locked and cleared.
        {
            let _held = q.lock_slot(1);
            let (missed, d) = q.drain_window(1, hz);
            assert_eq!(d, 0);
            assert_eq!(missed.busy_ms, None);
            assert!(missed.incomplete);
            assert_eq!(q.current_epoch(), 0);
            assert_eq!(q.stale_bits(), 0b11);
        }

        // Next drain acquires & clears slot 1 (bit 1) AND acquires & clears slot 0 (bit 0).
        let (rec, _) = q.drain_window(1, hz);
        assert_eq!(rec.busy_ms, None);
        assert!(rec.incomplete);
        assert_eq!(q.stale_bits(), 0);

        // Subsequent clean window succeeds with no stale bleed.
        q.push_at(0, 12_000_000, 5);
        let (clean, d) = q.drain_window(1, hz);
        assert_eq!(d, 0);
        assert!(!clean.incomplete);
        assert!((clean.busy_ms.unwrap() - 12.0).abs() < 0.001);
    }

    #[test]
    fn double_buffered_span_queue_flips_off_lock_and_recovers_from_stale_drain() {
        let hz = 1_000_000_000;
        let q = DoubleBufferedSpanQueue::new(1_024);

        q.push_at(10_000_000, 30_000_000, 10);
        q.push_at(20_000_000, 50_000_000, 12);
        let (w, drops) = q.drain_window(2, hz);
        assert_eq!(drops, 0);
        assert!(!w.incomplete);
        assert_eq!((w.min_frame, w.max_frame), (Some(10), Some(12)));
        assert!((w.busy_ms.unwrap() - 20.0).abs() < 0.001);

        // Hold old slot (slot 1): push counts contention; drain stamps slot 0, flips to epoch 2,
        // and leaves bit 1 set until slot 1 is actually locked and cleared.
        {
            let _held = q.lock_slot(1);
            q.push_at(1_000_000, 2_000_000, 20);
            let (missed, drops) = q.drain_window(1, hz);
            assert_eq!(missed.busy_ms, None);
            assert!(missed.incomplete);
            assert_eq!(drops, 1);
            assert_eq!(q.stale_bits() & 0b10, 0b10);
            assert_eq!(q.current_epoch(), 2);
        }
        // Hold slot 1 a second time: stale bit 1 must STILL remain set until cleared!
        {
            let _held = q.lock_slot(1);
            let (still_stale, _) = q.drain_window(1, hz);
            assert!(still_stale.incomplete);
            assert_eq!(q.stale_bits() & 0b10, 0b10);
        }
        // Release slot 1: recovery drains & clears stale bit(s).
        let (rec1, _) = q.drain_window(1, hz);
        assert!(rec1.incomplete);
        let (rec2, _) = q.drain_window(1, hz);
        assert!(rec2.incomplete || q.stale_bits() == 0);
        assert_eq!(q.stale_bits(), 0);

        q.push_at(0, 10_000_000, 30);
        let (clean, drops) = q.drain_window(1, hz);
        assert_eq!(drops, 0);
        assert!(!clean.incomplete);
        assert!((clean.busy_ms.unwrap() - 10.0).abs() < 0.001);
    }

    #[test]
    fn double_buffered_span_queue_multithreaded_stress() {
        let q = std::sync::Arc::new(DoubleBufferedSpanQueue::new(DEFAULT_SPAN_CAP));
        let mut handles = Vec::new();
        for t in 0..4u64 {
            let q = q.clone();
            handles.push(std::thread::spawn(move || {
                for i in 0..500u64 {
                    let s = (t * 1_000 + i) * 1_000;
                    q.push_at(s, s + 500, i + 1);
                }
            }));
        }
        let mut seen = 0u64;
        let mut drops = 0u64;
        for _ in 0..10 {
            let (w, d) = q.drain_window(10, 1_000_000_000);
            seen += w.span_count;
            drops += d + w.overflow_drops;
            std::thread::yield_now();
        }
        for h in handles {
            h.join().unwrap();
        }
        for _ in 0..3 {
            let (w, d) = q.drain_window(10, 1_000_000_000);
            seen += w.span_count;
            drops += d + w.overflow_drops;
        }
        assert_eq!(seen + drops, 2_000);
    }

    #[test]
    fn double_buffered_span_queue_flags_out_of_window_alignment() {
        let hz = 1_000_000_000;
        let q = DoubleBufferedSpanQueue::new(32);
        q.push_at(0, 10_000_000, 98);
        q.push_at(10_000_000, 20_000_000, 100);
        q.push_at(20_000_000, 30_000_000, 102);
        let (w, contention) = q.drain_window_aligned(3, hz, Some((100, 102)));
        assert_eq!(contention, 0);
        assert_eq!(w.span_count, 3);
        assert_eq!(w.measured_frames, 3);
        assert_eq!(w.in_window_frames, 2);
        assert_eq!(w.out_of_window_spans, 1);
        assert!(w.incomplete);
        assert_eq!(w.busy_ms, None, "rejected windows must not publish a GPU time");
    }

    #[test]
    fn aligned_windows_with_overflow_or_untagged_spans_have_no_busy_time() {
        let hz = 1_000_000_000;
        let q = DoubleBufferedSpanQueue::new(16);
        for i in 0..20 {
            q.push_at(i * 10, i * 10 + 5, 1);
        }
        let (overflow, _) = q.drain_window_aligned(1, hz, Some((1, 1)));
        assert_eq!(overflow.overflow_drops, 4);
        assert!(overflow.incomplete);
        assert_eq!(overflow.busy_ms, None);
        q.push_at(0, 1_000_000, 2);
        q.push_at(1_000_000, 2_000_000, 0);
        let (untagged, _) = q.drain_window_aligned(1, hz, Some((2, 2)));
        assert!(untagged.incomplete);
        assert_eq!(untagged.busy_ms, None);
        q.push_at(0, 2_000_000, 3);
        let (clean, _) = q.drain_window_aligned(1, hz, Some((3, 3)));
        assert!(!clean.incomplete);
        assert_eq!(clean.busy_ms, Some(2.0));
    }
}
