//! EXJIN original session telemetry aggregator (GPL-3.0-or-later).
//!
//! Collects bounded, fixed-capacity per-frame timing, scheduling, and memory
//! samples without heap growth on the hot path. Unavailable memory counters are
//! represented as `None` (unknown), never as `0`. Computes exact nearest-rank
//! percentiles (`p50`, `p95`, `p99`, `p99.9`), frame-to-frame jitter, stall
//! counts, dominant wait shares, and memory-pressure transitions for A/B
//! diagnostics.
//!
//! Wait timings overlap across worker threads and nested calls; reported wait
//! shares are therefore bounded to `[0.0, 1.0]` and must not be summed as
//! exclusive wall-clock fractions.

/// Default ring buffer capacity (600 frames = ~30 s at 20 FPS, ~10 s at 60 FPS).
pub const DEFAULT_CAPACITY: usize = 600;
const MIN_CAPACITY: usize = 1;
const MAX_CAPACITY: usize = 10_000;

/// Stall severity thresholds in microseconds.
pub const STALL_33MS_US: u32 = 33_333;
pub const STALL_50MS_US: u32 = 50_000;
pub const STALL_100MS_US: u32 = 100_000;
pub const STALL_250MS_US: u32 = 250_000;

/// One presented frame's timing, scheduling, and memory snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameSample {
    /// Total wall-clock interval between consecutive presents (microseconds).
    pub dt_us: u32,
    /// Swap-chain present wait/execution time (microseconds).
    pub present_us: u64,
    /// Frame preparation time before submission (microseconds).
    pub prep_us: u64,
    /// Explicit CPU wait on GPU completion (microseconds).
    pub gpu_wait_us: u64,
    /// Total wait on deferred command-list translation (microseconds).
    pub thin_wait_us: u64,
    /// Time closing deferred lists (microseconds).
    pub thin_close_us: u64,
    /// Time spent translating deferred work inline on the calling thread (microseconds).
    pub thin_inline_us: u64,
    /// Time sleeping while waiting for deferred workers (microseconds).
    pub thin_sleep_us: u64,
    /// Residency maintenance time during the frame (microseconds).
    pub residency_us: u64,
    /// Pipeline compilation wait time during the frame (microseconds).
    pub pso_wait_us: u64,
    /// Draw call count recorded for the frame.
    pub draws: u64,
    /// Inline card-copy count for the frame.
    pub card_copies: u64,
    /// Local VRAM usage snapshot (MiB), `None` if unavailable.
    pub vram_used_mb: Option<u32>,
    /// Effective local VRAM budget snapshot (MiB), `None` if unavailable.
    pub vram_budget_mb: Option<u32>,
    /// Free physical system RAM snapshot (MiB), `None` if unavailable.
    pub ram_free_mb: Option<u32>,
    /// Free system commit charge snapshot (MiB), `None` if unavailable.
    pub commit_free_mb: Option<u32>,
    /// Active card-memory pressure tier (0 = clear).
    pub pressure_level: u32,
    /// True when recorded during startup/warmup phase.
    pub warmup: bool,
}

/// Aggregated statistics over a window of recorded [`FrameSample`]s.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    /// Number of frames included in this summary.
    pub frames: usize,
    /// Average real (pre-frame-generation) frames per second.
    pub real_fps: f64,
    pub min_us: u32,
    pub mean_us: f64,
    pub p50_us: u32,
    pub p95_us: u32,
    pub p99_us: u32,
    pub p999_us: u32,
    pub max_us: u32,
    /// Median absolute delta between consecutive frame intervals (microseconds).
    pub median_delta_us: u32,
    /// Frames with `dt_us >= 33.333 ms`.
    pub stalls_33ms: usize,
    /// Frames with `dt_us >= 50 ms`.
    pub stalls_50ms: usize,
    /// Frames with `dt_us >= 100 ms`.
    pub stalls_100ms: usize,
    /// Frames with `dt_us >= 250 ms`.
    pub stalls_250ms: usize,
    /// Average per-frame wait/work times in microseconds.
    pub avg_present_us: f64,
    pub avg_prep_us: f64,
    pub avg_gpu_wait_us: f64,
    pub avg_thin_wait_us: f64,
    pub avg_thin_close_us: f64,
    pub avg_thin_inline_us: f64,
    pub avg_thin_sleep_us: f64,
    pub avg_residency_us: f64,
    pub avg_pso_wait_us: f64,
    /// Average draws and inline card copies per frame.
    pub avg_draws: f64,
    pub avg_card_copies: f64,
    /// Bounded `[0.0, 1.0]` share of mean frame interval (may overlap).
    pub inline_share: f64,
    pub sleep_share: f64,
    pub close_share: f64,
    pub gpu_share: f64,
    pub present_share: f64,
    pub residency_share: f64,
    /// Memory snapshots (`None` when unavailable) and pressure transitions.
    pub vram_used_mb_peak: Option<u32>,
    pub vram_budget_mb_min: Option<u32>,
    pub ram_free_mb_min: Option<u32>,
    pub commit_free_mb_min: Option<u32>,
    pub max_pressure_level: u32,
    pub pressure_raises: u32,
    pub pressure_recoveries: u32,
    /// Mean-of-slowest-1% low FPS (requires `frames >= 100`, else `None`).
    pub low_1pct_fps: Option<f64>,
    /// Mean-of-slowest-0.1% low FPS (requires `frames >= 1_000`, else `None`).
    pub low_01pct_fps: Option<f64>,
    /// Dominant wait accumulated strictly across `>=50 ms` hitch frames
    /// (`"none"` when zero hitches, `"unknown"` when hitch waits are unmeasured).
    pub hitch_spike_cause: &'static str,
}

fn fmt_opt_mb(v: Option<u32>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |m| m.to_string())
}

impl Summary {
    /// Compact structured single-line report suitable for runtime logs.
    pub fn fmt_log_line(&self) -> String {
        format!(
            "frames={} real_fps={:.1} p50_ms={:.1} p95_ms={:.1} p99_ms={:.1} max_ms={:.1} \
             jitter_ms={:.1} stalls_50={} stalls_100={} stalls_250={} \
             thin_inline_ms={:.2} thin_sleep_ms={:.2} thin_close_ms={:.2} gpu_wait_ms={:.2} \
             present_ms={:.2} residency_ms={:.2} vram_peak_mb={} vram_budget_min_mb={} \
             ram_free_min_mb={} commit_free_min_mb={} pressure_max={} raises={} recoveries={}",
            self.frames,
            self.real_fps,
            f64::from(self.p50_us) / 1e3,
            f64::from(self.p95_us) / 1e3,
            f64::from(self.p99_us) / 1e3,
            f64::from(self.max_us) / 1e3,
            f64::from(self.median_delta_us) / 1e3,
            self.stalls_50ms,
            self.stalls_100ms,
            self.stalls_250ms,
            self.avg_thin_inline_us / 1e3,
            self.avg_thin_sleep_us / 1e3,
            self.avg_thin_close_us / 1e3,
            self.avg_gpu_wait_us / 1e3,
            self.avg_present_us / 1e3,
            self.avg_residency_us / 1e3,
            fmt_opt_mb(self.vram_used_mb_peak),
            fmt_opt_mb(self.vram_budget_mb_min),
            fmt_opt_mb(self.ram_free_mb_min),
            fmt_opt_mb(self.commit_free_mb_min),
            self.max_pressure_level,
            self.pressure_raises,
            self.pressure_recoveries,
        )
    }
}

/// Fixed-capacity ring buffer of recent [`FrameSample`]s.
///
/// Pre-allocates both its sample storage and reusable scratch vectors for
/// percentile sorting so summarizing does not allocate repeatedly.
pub struct FrameRing {
    buf: Vec<FrameSample>,
    scratch_dt: Vec<u32>,
    scratch_delta: Vec<u32>,
    cap: usize,
    head: usize,
    len: usize,
    prev_pressure: Option<u32>,
    total_frames: u64,
    pressure_raises: u32,
    pressure_recoveries: u32,
}

impl FrameRing {
    /// Creates a new ring buffer with capacity clamped to `1..=10_000`.
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.clamp(MIN_CAPACITY, MAX_CAPACITY);
        Self {
            buf: Vec::with_capacity(cap),
            scratch_dt: Vec::with_capacity(cap),
            scratch_delta: Vec::with_capacity(cap),
            cap,
            head: 0,
            len: 0,
            prev_pressure: None,
            total_frames: 0,
            pressure_raises: 0,
            pressure_recoveries: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.cap
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// Records one frame sample in O(1) time without allocating.
    pub fn push(&mut self, sample: FrameSample) {
        if let Some(prev) = self.prev_pressure {
            if sample.pressure_level > prev {
                self.pressure_raises = self.pressure_raises.saturating_add(1);
            } else if sample.pressure_level < prev {
                self.pressure_recoveries = self.pressure_recoveries.saturating_add(1);
            }
        }
        self.prev_pressure = Some(sample.pressure_level);
        self.total_frames = self.total_frames.saturating_add(1);

        if self.buf.len() < self.cap {
            self.buf.push(sample);
            self.len = self.buf.len();
            self.head = self.len % self.cap;
        } else {
            self.buf[self.head] = sample;
            self.head = (self.head + 1) % self.cap;
            self.len = self.cap;
        }
    }

    /// Clears all buffered samples and transition counters while keeping capacity.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.scratch_dt.clear();
        self.scratch_delta.clear();
        self.head = 0;
        self.len = 0;
        self.prev_pressure = None;
        self.total_frames = 0;
        self.pressure_raises = 0;
        self.pressure_recoveries = 0;
    }

    /// Starts a new disjoint reporting window while keeping allocated capacity,
    /// `total_frames`, and `prev_pressure` so boundary transitions are preserved.
    pub fn clear_window(&mut self) {
        self.buf.clear();
        self.scratch_dt.clear();
        self.scratch_delta.clear();
        self.head = 0;
        self.len = 0;
        self.pressure_raises = 0;
        self.pressure_recoveries = 0;
    }

    /// Computes a full [`Summary`] over the currently buffered samples.
    pub fn summarize(&mut self) -> Summary {
        if self.len == 0 {
            return Summary::default();
        }
        self.scratch_dt.clear();
        self.scratch_delta.clear();

        let start = if self.len == self.cap { self.head } else { 0 };
        let mut sum_dt: u128 = 0;
        let mut sum_present: u128 = 0;
        let mut sum_prep: u128 = 0;
        let mut sum_gpu_wait: u128 = 0;
        let mut sum_thin_wait: u128 = 0;
        let mut sum_thin_close: u128 = 0;
        let mut sum_thin_inline: u128 = 0;
        let mut sum_thin_sleep: u128 = 0;
        let mut sum_residency: u128 = 0;
        let mut sum_pso_wait: u128 = 0;
        let mut sum_draws: u128 = 0;
        let mut sum_copies: u128 = 0;

        let mut stalls_33ms = 0usize;
        let mut stalls_50ms = 0usize;
        let mut stalls_100ms = 0usize;
        let mut stalls_250ms = 0usize;
        let mut hitch_gpu_wait: u128 = 0;
        let mut hitch_present: u128 = 0;
        let mut hitch_pso_wait: u128 = 0;
        let mut hitch_residency: u128 = 0;
        let mut hitch_thin_inline: u128 = 0;
        let mut hitch_thin_sleep: u128 = 0;
        let mut hitch_prep: u128 = 0;

        let mut vram_used_mb_peak: Option<u32> = None;
        let mut vram_budget_mb_min: Option<u32> = None;
        let mut ram_free_mb_min: Option<u32> = None;
        let mut commit_free_mb_min: Option<u32> = None;
        let mut max_pressure_level = 0u32;
        let mut prev_dt: Option<u32> = None;

        for offset in 0..self.len {
            let s = &self.buf[(start + offset) % self.cap];
            self.scratch_dt.push(s.dt_us);
            if let Some(p) = prev_dt {
                self.scratch_delta.push(s.dt_us.abs_diff(p));
            }
            prev_dt = Some(s.dt_us);

            sum_dt = sum_dt.saturating_add(u128::from(s.dt_us));
            sum_present = sum_present.saturating_add(u128::from(s.present_us));
            sum_prep = sum_prep.saturating_add(u128::from(s.prep_us));
            sum_gpu_wait = sum_gpu_wait.saturating_add(u128::from(s.gpu_wait_us));
            sum_thin_wait = sum_thin_wait.saturating_add(u128::from(s.thin_wait_us));
            sum_thin_close = sum_thin_close.saturating_add(u128::from(s.thin_close_us));
            sum_thin_inline = sum_thin_inline.saturating_add(u128::from(s.thin_inline_us));
            sum_thin_sleep = sum_thin_sleep.saturating_add(u128::from(s.thin_sleep_us));
            sum_residency = sum_residency.saturating_add(u128::from(s.residency_us));
            sum_pso_wait = sum_pso_wait.saturating_add(u128::from(s.pso_wait_us));
            sum_draws = sum_draws.saturating_add(u128::from(s.draws));
            sum_copies = sum_copies.saturating_add(u128::from(s.card_copies));

            if s.dt_us >= STALL_33MS_US {
                stalls_33ms += 1;
            }
            if s.dt_us >= STALL_50MS_US {
                stalls_50ms += 1;
                hitch_gpu_wait = hitch_gpu_wait.saturating_add(u128::from(s.gpu_wait_us));
                hitch_present = hitch_present.saturating_add(u128::from(s.present_us));
                hitch_pso_wait = hitch_pso_wait.saturating_add(u128::from(s.pso_wait_us));
                hitch_residency = hitch_residency.saturating_add(u128::from(s.residency_us));
                hitch_thin_inline = hitch_thin_inline.saturating_add(u128::from(s.thin_inline_us));
                hitch_thin_sleep = hitch_thin_sleep.saturating_add(u128::from(s.thin_sleep_us));
                hitch_prep = hitch_prep.saturating_add(u128::from(s.prep_us));
            }
            if s.dt_us >= STALL_100MS_US {
                stalls_100ms += 1;
            }
            if s.dt_us >= STALL_250MS_US {
                stalls_250ms += 1;
            }

            if let Some(u) = s.vram_used_mb {
                vram_used_mb_peak = Some(vram_used_mb_peak.map_or(u, |p| p.max(u)));
            }
            if let Some(b) = s.vram_budget_mb {
                vram_budget_mb_min = Some(vram_budget_mb_min.map_or(b, |m| m.min(b)));
            }
            if let Some(r) = s.ram_free_mb {
                ram_free_mb_min = Some(ram_free_mb_min.map_or(r, |m| m.min(r)));
            }
            if let Some(c) = s.commit_free_mb {
                commit_free_mb_min = Some(commit_free_mb_min.map_or(c, |m| m.min(c)));
            }
            max_pressure_level = max_pressure_level.max(s.pressure_level);
        }

        self.scratch_dt.sort_unstable();
        self.scratch_delta.sort_unstable();

        let n = self.len as f64;
        let mean_us = sum_dt as f64 / n;
        let real_fps = if mean_us > 0.0 { 1_000_000.0 / mean_us } else { 0.0 };

        // Industry-standard 1% and 0.1% low FPS = 1e6 / mean(slowest k% intervals).
        // Require at least 100 samples for 1% low and 1,000 samples for 0.1% low.
        let tail_low_fps = |min_samples: usize, denom: usize| -> Option<f64> {
            if self.len < min_samples {
                return None;
            }
            let k = (self.len / denom).max(1);
            let tail = &self.scratch_dt[self.len - k..];
            let tail_sum: u128 = tail.iter().map(|&v| u128::from(v)).sum();
            let tail_mean = tail_sum as f64 / k as f64;
            (tail_mean > 0.0).then(|| 1_000_000.0 / tail_mean)
        };
        let low_1pct_fps = tail_low_fps(100, 100);
        let low_01pct_fps = tail_low_fps(1_000, 1_000);

        let hitch_spike_cause = if stalls_50ms == 0 {
            "none"
        } else {
            let candidates = [
                ("gpu_wait", hitch_gpu_wait),
                ("present", hitch_present),
                ("pso_wait", hitch_pso_wait),
                ("residency", hitch_residency),
                ("thin_inline", hitch_thin_inline),
                ("thin_sleep", hitch_thin_sleep),
                ("prep", hitch_prep),
            ];
            let mut best = ("unknown", 0u128);
            for (name, val) in candidates {
                if val > best.1 {
                    best = (name, val);
                }
            }
            best.0
        };

        let avg_present_us = sum_present as f64 / n;
        let avg_prep_us = sum_prep as f64 / n;
        let avg_gpu_wait_us = sum_gpu_wait as f64 / n;
        let avg_thin_wait_us = sum_thin_wait as f64 / n;
        let avg_thin_close_us = sum_thin_close as f64 / n;
        let avg_thin_inline_us = sum_thin_inline as f64 / n;
        let avg_thin_sleep_us = sum_thin_sleep as f64 / n;
        let avg_residency_us = sum_residency as f64 / n;
        let avg_pso_wait_us = sum_pso_wait as f64 / n;

        let share = |avg: f64| -> f64 {
            if mean_us <= 0.0 {
                0.0
            } else {
                (avg / mean_us).clamp(0.0, 1.0)
            }
        };

        Summary {
            frames: self.len,
            real_fps,
            min_us: self.scratch_dt[0],
            mean_us,
            p50_us: percentile_nearest_rank(&self.scratch_dt, 500),
            p95_us: percentile_nearest_rank(&self.scratch_dt, 950),
            p99_us: percentile_nearest_rank(&self.scratch_dt, 990),
            p999_us: percentile_nearest_rank(&self.scratch_dt, 999),
            max_us: *self.scratch_dt.last().unwrap_or(&0),
            median_delta_us: if self.scratch_delta.is_empty() {
                0
            } else {
                percentile_nearest_rank(&self.scratch_delta, 500)
            },
            stalls_33ms,
            stalls_50ms,
            stalls_100ms,
            stalls_250ms,
            avg_present_us,
            avg_prep_us,
            avg_gpu_wait_us,
            avg_thin_wait_us,
            avg_thin_close_us,
            avg_thin_inline_us,
            avg_thin_sleep_us,
            avg_residency_us,
            avg_pso_wait_us,
            avg_draws: sum_draws as f64 / n,
            avg_card_copies: sum_copies as f64 / n,
            inline_share: share(avg_thin_inline_us),
            sleep_share: share(avg_thin_sleep_us),
            close_share: share(avg_thin_close_us),
            gpu_share: share(avg_gpu_wait_us),
            present_share: share(avg_present_us),
            residency_share: share(avg_residency_us),
            vram_used_mb_peak,
            vram_budget_mb_min,
            ram_free_mb_min,
            commit_free_mb_min,
            max_pressure_level,
            pressure_raises: self.pressure_raises,
            pressure_recoveries: self.pressure_recoveries,
            low_1pct_fps,
            low_01pct_fps,
            hitch_spike_cause,
        }
    }

    pub fn drain_summary(&mut self) -> Summary {
        let s = self.summarize();
        self.reset();
        s
    }
}

fn percentile_nearest_rank(sorted: &[u32], per_mille: usize) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    let p = per_mille.min(1000);
    if p == 0 {
        return sorted[0];
    }
    let n = sorted.len();
    let rank = (p * n).div_ceil(1000);
    let idx = rank.saturating_sub(1).min(n - 1);
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dt(dt_us: u32) -> FrameSample {
        FrameSample { dt_us, ..FrameSample::default() }
    }

    #[test]
    fn empty_and_single_sample_summaries_keep_unknown_as_none() {
        let mut ring = FrameRing::new(0);
        assert_eq!(ring.capacity(), MIN_CAPACITY);
        assert!(ring.is_empty());
        assert_eq!(ring.summarize(), Summary::default());

        ring.push(FrameSample { dt_us: 0, thin_inline_us: 5000, ..FrameSample::default() });
        let s = ring.summarize();
        assert_eq!(s.frames, 1);
        assert_eq!(s.real_fps, 0.0);
        assert_eq!(s.inline_share, 0.0);
        assert_eq!(s.median_delta_us, 0);
        assert_eq!(s.vram_used_mb_peak, None);
        assert_eq!(s.vram_budget_mb_min, None);
        assert_eq!(s.ram_free_mb_min, None);
        assert_eq!(s.commit_free_mb_min, None);
        assert!(s.fmt_log_line().contains("ram_free_min_mb=unknown"));
    }

    #[test]
    fn exact_percentiles_and_stall_buckets() {
        let mut ring = FrameRing::new(200);
        for i in 1u32..=100 {
            ring.push(sample_dt(i * 1_000));
        }
        let s = ring.summarize();
        assert_eq!(s.frames, 100);
        assert_eq!(s.min_us, 1_000);
        assert_eq!(s.p50_us, 50_000);
        assert_eq!(s.p95_us, 95_000);
        assert_eq!(s.p99_us, 99_000);
        assert_eq!(s.p999_us, 100_000);
        assert_eq!(s.max_us, 100_000);
        assert_eq!(s.median_delta_us, 1_000);
        assert_eq!(s.stalls_33ms, 67);
        assert_eq!(s.stalls_50ms, 51);
        assert_eq!(s.stalls_100ms, 1);
        assert_eq!(s.stalls_250ms, 0);
    }

    #[test]
    fn ring_wrap_around_keeps_latest_window_and_tracks_pressure_transitions() {
        let mut ring = FrameRing::new(4);
        let levels = [0, 1, 2, 2, 1, 0, 3];
        for (idx, &lvl) in levels.iter().enumerate() {
            ring.push(FrameSample {
                dt_us: (idx as u32 + 1) * 20_000,
                pressure_level: lvl,
                vram_used_mb: Some(4_000 + (idx as u32 * 200)),
                vram_budget_mb: Some(5_100),
                ram_free_mb: Some(5_000 - (idx as u32 * 100)),
                commit_free_mb: Some(7_000 - (idx as u32 * 200)),
                ..FrameSample::default()
            });
        }
        assert_eq!(ring.len(), 4);
        assert_eq!(ring.total_frames(), 7);
        let s = ring.summarize();
        assert_eq!(s.min_us, 80_000);
        assert_eq!(s.max_us, 140_000);
        assert_eq!(s.pressure_raises, 3);
        assert_eq!(s.pressure_recoveries, 2);
        assert_eq!(s.max_pressure_level, 3);
        assert_eq!(s.vram_used_mb_peak, Some(5_200));
        assert_eq!(s.vram_budget_mb_min, Some(5_100));
        assert_eq!(s.ram_free_mb_min, Some(4_400));
        assert_eq!(s.commit_free_mb_min, Some(5_800));

        let drained = ring.drain_summary();
        assert_eq!(drained.frames, 4);
        assert!(ring.is_empty());
        assert_eq!(ring.total_frames(), 0);
        assert_eq!(ring.summarize().pressure_raises, 0);
    }

    #[test]
    fn overlapping_waits_are_clamped_and_handles_v019_rtx3050_trace() {
        let trace = [
            (92_400, 12_700, 8_100, 3_200, 38_600, 79, 24_533, 13_662),
            (102_900, 12_600, 10_400, 8_900, 43_800, 73, 27_997, 15_484),
            (99_700, 13_000, 7_700, 200, 59_100, 70, 20_303, 38_470),
            (112_100, 300, 7_000, 0, 48_000, 75, 21_306, 26_381),
            (96_400, 4_000, 8_400, 0, 55_900, 87, 36_882, 18_638),
        ];
        let mut ring = FrameRing::new(16);
        for (dt, pres, prep, gpu, tw, tc, ti, ts) in trace {
            ring.push(FrameSample {
                dt_us: dt,
                present_us: pres,
                prep_us: prep,
                gpu_wait_us: gpu,
                thin_wait_us: tw,
                thin_close_us: tc,
                thin_inline_us: ti,
                thin_sleep_us: ts,
                draws: 7_855,
                card_copies: 20,
                ..FrameSample::default()
            });
        }
        ring.push(FrameSample {
            dt_us: 100_000,
            thin_inline_us: 5_000_000,
            ..FrameSample::default()
        });
        let s = ring.summarize();
        assert_eq!(s.stalls_50ms, 6);
        assert_eq!(s.stalls_100ms, 3);
        assert!((0.0..=1.0).contains(&s.inline_share));
        assert!((0.0..=1.0).contains(&s.sleep_share));
        assert!((0.0..=1.0).contains(&s.close_share));
        assert!(s.fmt_log_line().contains("real_fps="));
        assert!(s.fmt_log_line().contains("p99_ms="));
    }

    #[test]
    fn max_capacity_and_u32_max_do_not_overflow() {
        let mut ring = FrameRing::new(usize::MAX);
        assert_eq!(ring.capacity(), MAX_CAPACITY);
        ring.push(sample_dt(u32::MAX));
        ring.push(sample_dt(0));
        let s = ring.summarize();
        assert_eq!(s.max_us, u32::MAX);
        assert_eq!(s.median_delta_us, u32::MAX);
        assert_eq!(s.stalls_250ms, 1);
    }

    #[test]
    fn exact_lows_require_sufficient_samples_and_use_tail_mean() {
        let mut small = FrameRing::new(100);
        for _ in 0..99 {
            small.push(sample_dt(20_000));
        }
        let s99 = small.summarize();
        assert_eq!(s99.low_1pct_fps, None);
        assert_eq!(s99.low_01pct_fps, None);

        small.push(sample_dt(100_000)); // slowest 1 of 100 = 100 ms -> 10.0 FPS
        let s100 = small.summarize();
        assert!((s100.low_1pct_fps.unwrap() - 10.0).abs() < 0.01);
        assert_eq!(s100.low_01pct_fps, None);

        let mut big = FrameRing::new(1_000);
        for _ in 0..990 {
            big.push(sample_dt(16_000));
        }
        for _ in 0..9 {
            big.push(sample_dt(50_000));
        }
        big.push(sample_dt(200_000)); // slowest 1 of 1,000 = 200 ms -> 5.0 FPS
        let s1000 = big.summarize();
        // Slowest 10 mean = (9*50_000 + 200_000)/10 = 65_000 us -> 15.38 FPS
        assert!((s1000.low_1pct_fps.unwrap() - (1_000_000.0 / 65_000.0)).abs() < 0.01);
        assert!((s1000.low_01pct_fps.unwrap() - 5.0).abs() < 0.01);
    }

    #[test]
    fn hitch_spike_cause_uses_hitch_frames_only() {
        let mut ring = FrameRing::new(100);
        // 95 fast frames dominated by gpu_wait (15 ms each = 1,425 ms total).
        for _ in 0..95 {
            ring.push(FrameSample {
                dt_us: 20_000,
                gpu_wait_us: 15_000,
                pso_wait_us: 0,
                ..FrameSample::default()
            });
        }
        // 5 hitch frames dominated by pso_wait (200 ms each = 1,000 ms total).
        for _ in 0..5 {
            ring.push(FrameSample {
                dt_us: 220_000,
                gpu_wait_us: 5_000,
                pso_wait_us: 200_000,
                ..FrameSample::default()
            });
        }
        let s = ring.summarize();
        // Whole-window average would wrongly blame gpu_wait; hitch-only blames pso_wait!
        assert!(s.avg_gpu_wait_us > s.avg_pso_wait_us);
        assert_eq!(s.hitch_spike_cause, "pso_wait");
    }
}
