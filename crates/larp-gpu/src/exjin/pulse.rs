//! EXJIN Pulse — original CPU topology detection, async telemetry pipeline,
//! and adaptive scheduling policy (GPL-3.0-or-later).
//!
//! Moves percentile sorting, bottleneck classification, and structured logging
//! off the presentation-critical thread via a bounded non-blocking queue
//! ([`PulseChannel`]), and provides pure, deterministic parsers for Windows
//! `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` (`RelationProcessorCore`) records
//! and Linux `cpu_capacity` sysfs entries without hardcoding any CPU model.
//!
//! Architectural notes: independently designed using documented Win32/Linux
//! interfaces; no code copied from upstream ports.

use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};

use super::pacing::{CpuTopology, PacingController, PolicyMode, ScheduleAdvice, Thresholds, WorkerBudgetPlan, plan_worker_budget};
use super::telemetry::{DEFAULT_CAPACITY, FrameRing, FrameSample, Summary};

/// One parsed physical core record from OS topology APIs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoreRecord {
    /// Logical processor count (SMT threads) belonging to this core.
    pub logical_threads: u32,
    /// Relative efficiency/performance class (higher = faster P-core).
    pub efficiency_class: u8,
}

/// Derives [`CpuTopology`] from a slice of OS core records.
///
/// Works identically for homogeneous CPUs (all cores share one class) and
/// hybrid P/E CPUs (multiple classes: highest class = P-cores, lower = E-cores).
pub fn topology_from_core_records(records: &[CoreRecord]) -> Option<CpuTopology> {
    if records.is_empty() {
        return None;
    }
    let mut logical_cores = 0u32;
    let mut max_class = 0u8;
    let mut min_class = u8::MAX;
    for r in records {
        logical_cores = logical_cores.saturating_add(r.logical_threads.max(1));
        max_class = max_class.max(r.efficiency_class);
        min_class = min_class.min(r.efficiency_class);
    }
    if max_class > min_class {
        let mut p_cores = 0u32;
        let mut e_cores = 0u32;
        for r in records {
            if r.efficiency_class == max_class {
                p_cores = p_cores.saturating_add(1);
            } else {
                e_cores = e_cores.saturating_add(1);
            }
        }
        Some(CpuTopology { logical_cores, p_cores, e_cores })
    } else {
        Some(CpuTopology { logical_cores, p_cores: 0, e_cores: 0 })
    }
}

/// Parses raw bytes returned by Win32 `GetLogicalProcessorInformationEx(RelationProcessorCore)`.
///
/// Layout (documented Win32 ABI, x86-64/ARM64):
/// - `u32` `Relationship` (`0` = `RelationProcessorCore`)
/// - `u32` `Size` (total bytes of this variable-length record, minimum 48)
/// - `u8` `Flags` (offset +8)
/// - `u8` `EfficiencyClass` (offset +9; higher = higher performance / P-core)
/// - `u16` `GroupCount` (offset +30)
/// - `GroupCount` `GROUP_AFFINITY` entries (16 bytes each starting at offset +32;
///   first 8 bytes = `usize`/`u64` affinity mask).
///
/// Safely rejects truncated, misaligned, zero-size, or malformed records.
pub fn parse_windows_relation_processor_core(buf: &[u8]) -> Option<CpuTopology> {
    const RELATION_PROCESSOR_CORE: u32 = 0;
    const MIN_RECORD_BYTES: usize = 48;
    const GROUP_AFFINITY_BYTES: usize = 16;

    let mut offset = 0usize;
    let mut records = Vec::new();
    while offset < buf.len() {
        let remaining = buf.len() - offset;
        if remaining < 8 {
            break;
        }
        let relationship = u32::from_le_bytes(buf[offset..offset + 4].try_into().ok()?);
        let size = u32::from_le_bytes(buf[offset + 4..offset + 8].try_into().ok()?) as usize;
        if size < 8 || size > remaining {
            return None;
        }
        if relationship == RELATION_PROCESSOR_CORE && size >= MIN_RECORD_BYTES {
            let efficiency_class = buf[offset + 9];
            let group_count = u16::from_le_bytes(buf[offset + 30..offset + 32].try_into().ok()?) as usize;
            let needed = 32usize.saturating_add(group_count.saturating_mul(GROUP_AFFINITY_BYTES));
            if group_count > 0 && needed <= size {
                let mut threads = 0u32;
                for g in 0..group_count {
                    let g_off = offset + 32 + g * GROUP_AFFINITY_BYTES;
                    let mask = u64::from_le_bytes(buf[g_off..g_off + 8].try_into().ok()?);
                    threads = threads.saturating_add(mask.count_ones());
                }
                if threads > 0 {
                    records.push(CoreRecord { logical_threads: threads, efficiency_class });
                }
            }
        }
        offset += size;
    }
    topology_from_core_records(&records)
}

/// Alignment-safe entry point taking a `u64`-aligned buffer returned by Win32
/// `GetLogicalProcessorInformationEx(RelationProcessorCore)`.
///
/// Validates `byte_len <= words.len() * 8` and rejects truncated or malformed
/// processor-group records safely without unsafe pointer casts.
pub fn parse_windows_topology_words(words: &[u64], byte_len: usize) -> Option<CpuTopology> {
    let max_bytes = words.len().checked_mul(8)?;
    if byte_len == 0 || byte_len > max_bytes {
        return None;
    }
    let mut bytes = Vec::with_capacity(byte_len);
    for &w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    bytes.truncate(byte_len);
    parse_windows_relation_processor_core(&bytes)
}

/// Parses Linux per-CPU `cpu_capacity` values (one entry per logical CPU, e.g. `1024` vs `512`).
///
/// Groups logical CPUs by capacity when distinct capacities exist.
/// Returns `None` if input is empty or all entries are zero.
pub fn topology_from_linux_capacities(capacities: &[u32]) -> Option<CpuTopology> {
    let valid: Vec<u32> = capacities.iter().copied().filter(|&c| c > 0).collect();
    if valid.is_empty() {
        return None;
    }
    let logical_cores = valid.len() as u32;
    let max_cap = *valid.iter().max()?;
    let min_cap = *valid.iter().min()?;
    if max_cap == min_cap {
        return Some(CpuTopology { logical_cores, p_cores: 0, e_cores: 0 });
    }
    let p_logical = valid.iter().filter(|&&c| c == max_cap).count() as u32;
    let e_logical = logical_cores.saturating_sub(p_logical);
    Some(CpuTopology {
        logical_cores,
        p_cores: p_logical.max(1),
        e_cores: e_logical.max(1),
    })
}

/// Best-effort CPU topology detection on non-Windows platforms via `/sys`.
#[cfg(not(windows))]
pub fn detect_topology_linux_or_fallback(fallback_logical: u32) -> CpuTopology {
    let mut caps = Vec::new();
    for cpu in 0..fallback_logical.max(1).min(512) {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/cpu_capacity");
        let Ok(raw) = std::fs::read_to_string(path) else {
            break;
        };
        if let Ok(val) = raw.trim().parse::<u32>() {
            caps.push(val);
        }
    }
    topology_from_linux_capacities(&caps).unwrap_or(CpuTopology {
        logical_cores: fallback_logical.max(1),
        p_cores: 0,
        e_cores: 0,
    })
}

/// Messages sent from the presentation thread to the background Pulse processor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PulseMsg {
    Frame(FrameSample),
    Flush,
    Shutdown,
}

/// Bounded, non-blocking producer handle used on the presentation thread.
///
/// Drops samples gracefully under extreme backpressure instead of blocking
/// `Present()`. Dropped count is exposed for diagnostic honesty.
pub struct PulseProducer {
    tx: SyncSender<PulseMsg>,
    dropped: std::sync::atomic::AtomicU64,
}

impl PulseProducer {
    pub fn try_send_frame(&self, sample: FrameSample) -> bool {
        match self.tx.try_send(PulseMsg::Frame(sample)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                false
            }
        }
    }

    pub fn try_flush(&self) -> bool {
        self.tx.try_send(PulseMsg::Flush).is_ok()
    }

    pub fn try_shutdown(&self) -> bool {
        self.tx.try_send(PulseMsg::Shutdown).is_ok()
    }

    pub fn dropped_samples(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Output emitted by [`PulseProcessor`] whenever a reporting window closes.
#[derive(Clone, Debug, PartialEq)]
pub struct PulseReport {
    pub summary: Summary,
    pub advice: ScheduleAdvice,
    pub mode: PolicyMode,
    /// Monotonic 1-based reporting window identifier.
    pub window_id: u64,
    /// Exact number of frame samples included in this window.
    pub window_samples: usize,
    /// Inclusive first frame sequence index in this window.
    pub window_start_frame: u64,
    /// Inclusive last frame sequence index in this window.
    pub window_end_frame: u64,
    /// Window aggregation mode (`"disjoint"` — non-overlapping consecutive windows).
    pub window_mode: &'static str,
    /// Whether any sample in this window was recorded during startup/warmup.
    pub warmup: bool,
    /// Exact count of samples marked warmup in this window.
    pub warmup_frames: u64,
    /// Exact count of samples not marked warmup in this window.
    pub non_warmup_frames: u64,
}

/// Background state machine that aggregates frames, sorts percentiles, and
/// computes scheduling advisories entirely off the presentation thread.
pub struct PulseProcessor {
    ring: FrameRing,
    pacing: PacingController,
    mode: PolicyMode,
    report_every: u64,
    since_report: u64,
    frames_seen: u64,
    window_start_frame: u64,
    window_warmup_frames: u64,
    window_non_warmup_frames: u64,
    reports_emitted: u64,
    plan: WorkerBudgetPlan,
}

impl PulseProcessor {
    pub fn new(topo: CpuTopology, current_workers: u32, mode: PolicyMode, report_every: u64) -> Self {
        let plan = plan_worker_budget(topo, current_workers);
        let report_every = report_every.clamp(30, 3_600);
        Self {
            ring: FrameRing::new(DEFAULT_CAPACITY.max(report_every as usize)),
            pacing: PacingController::new(Thresholds::default(), plan),
            mode,
            report_every,
            since_report: 0,
            frames_seen: 0,
            window_start_frame: 1,
            window_warmup_frames: 0,
            window_non_warmup_frames: 0,
            reports_emitted: 0,
            plan,
        }
    }

    pub fn plan(&self) -> WorkerBudgetPlan {
        self.plan
    }

    pub fn reports_emitted(&self) -> u64 {
        self.reports_emitted
    }

    /// Processes a single message; returns `Some(PulseReport)` when a window completes.
    pub fn handle(&mut self, msg: PulseMsg) -> Option<PulseReport> {
        match msg {
            PulseMsg::Frame(sample) => {
                self.frames_seen = self.frames_seen.saturating_add(1);
                if sample.warmup {
                    self.window_warmup_frames = self.window_warmup_frames.saturating_add(1);
                } else {
                    self.window_non_warmup_frames = self.window_non_warmup_frames.saturating_add(1);
                }
                self.ring.push(sample);
                self.since_report = self.since_report.saturating_add(1);
                if self.since_report < self.report_every {
                    return None;
                }
                self.emit()
            }
            PulseMsg::Flush => (!self.ring.is_empty()).then(|| self.emit()).flatten(),
            PulseMsg::Shutdown => {
                self.pacing.cancel();
                None
            }
        }
    }

    fn emit(&mut self) -> Option<PulseReport> {
        let summary = self.ring.summarize();
        let window_samples = summary.frames;
        let window_start_frame = self.window_start_frame;
        let window_end_frame = self.frames_seen;
        let warmup_frames = self.window_warmup_frames;
        let non_warmup_frames = self.window_non_warmup_frames;
        let warmup = warmup_frames > 0;
        self.ring.clear_window();
        self.since_report = 0;
        self.window_start_frame = self.frames_seen.saturating_add(1);
        self.window_warmup_frames = 0;
        self.window_non_warmup_frames = 0;
        let advice = if self.mode != PolicyMode::Off {
            self.pacing.observe(&summary)
        } else {
            ScheduleAdvice::KeepDefault
        };
        self.reports_emitted = self.reports_emitted.saturating_add(1);
        Some(PulseReport {
            summary,
            advice,
            mode: self.mode,
            window_id: self.reports_emitted,
            window_samples,
            window_start_frame,
            window_end_frame,
            window_mode: "disjoint",
            warmup,
            warmup_frames,
            non_warmup_frames,
        })
    }

    /// Drains all currently queued messages without blocking.
    pub fn drain_channel(&mut self, rx: &Receiver<PulseMsg>) -> Vec<PulseReport> {
        let mut out = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            if let Some(report) = self.handle(msg) {
                out.push(report);
            }
        }
        out
    }
}

/// Creates a bounded Pulse producer/receiver pair (`capacity` clamped `>= 16`).
pub fn pulse_channel(capacity: usize) -> (PulseProducer, Receiver<PulseMsg>) {
    let (tx, rx) = mpsc::sync_channel(capacity.clamp(16, 4_096));
    (
        PulseProducer {
            tx,
            dropped: std::sync::atomic::AtomicU64::new(0),
        },
        rx,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win_core_record(efficiency_class: u8, mask: u64) -> Vec<u8> {
        let mut rec = vec![0u8; 48];
        rec[0..4].copy_from_slice(&0u32.to_le_bytes()); // RelationProcessorCore
        rec[4..8].copy_from_slice(&48u32.to_le_bytes());
        rec[9] = efficiency_class;
        rec[30..32].copy_from_slice(&1u16.to_le_bytes()); // GroupCount = 1
        rec[32..40].copy_from_slice(&mask.to_le_bytes());
        rec
    }

    #[test]
    fn parses_windows_hybrid_4p_8e_and_homogeneous_records() {
        let mut buf = Vec::new();
        // 4 P-cores with SMT (2 bits each) at class 1.
        for i in 0..4u32 {
            buf.extend_from_slice(&win_core_record(1, 0b11u64 << (i * 2)));
        }
        // 8 E-cores (1 bit each) at class 0.
        for i in 0..8u32 {
            buf.extend_from_slice(&win_core_record(0, 1u64 << (8 + i)));
        }
        let topo = parse_windows_relation_processor_core(&buf).unwrap();
        assert_eq!(topo, CpuTopology { logical_cores: 16, p_cores: 4, e_cores: 8 });
        assert!(topo.is_hybrid());

        // Truncated/corrupt buffer returns None safely.
        assert_eq!(parse_windows_relation_processor_core(&buf[..20]), None);
        let mut bad = win_core_record(1, 0b11);
        bad[4..8].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(parse_windows_relation_processor_core(&bad), None);

        // Homogeneous CPU.
        let mut homo = Vec::new();
        for i in 0..6u32 {
            homo.extend_from_slice(&win_core_record(0, 0b11u64 << (i * 2)));
        }
        let h = parse_windows_relation_processor_core(&homo).unwrap();
        assert_eq!(h, CpuTopology { logical_cores: 12, p_cores: 0, e_cores: 0 });
        assert!(!h.is_hybrid());
    }

    #[test]
    fn parses_linux_capacities_and_handles_empty() {
        assert_eq!(topology_from_linux_capacities(&[]), None);
        assert_eq!(topology_from_linux_capacities(&[0, 0]), None);
        let homo = topology_from_linux_capacities(&[1024; 8]).unwrap();
        assert_eq!(homo, CpuTopology { logical_cores: 8, p_cores: 0, e_cores: 0 });
        let hyb = topology_from_linux_capacities(&[1024, 1024, 1024, 1024, 512, 512, 512, 512]).unwrap();
        assert!(hyb.is_hybrid());
        assert_eq!(hyb.logical_cores, 8);
    }

    #[test]
    fn pulse_channel_drops_instead_of_blocking_and_emits_reports_off_thread() {
        let (prod, rx) = pulse_channel(16);
        let mut sent = 0usize;
        for i in 0..32u32 {
            if prod.try_send_frame(FrameSample { dt_us: 50_000 + i * 100, thin_inline_us: 15_000, thin_sleep_us: 10_000, ..Default::default() }) {
                sent += 1;
            }
        }
        assert_eq!(sent, 16);
        assert_eq!(prod.dropped_samples(), 16);

        let topo = CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 };
        let mut proc = PulseProcessor::new(topo, 5, PolicyMode::Observe, 30);
        let mut reports = proc.drain_channel(&rx);
        assert!(reports.is_empty());
        assert!(proc.handle(PulseMsg::Flush).is_some());
        assert_eq!(proc.reports_emitted(), 1);
        assert!(proc.handle(PulseMsg::Shutdown).is_none());
        reports.clear();
    }

    #[test]
    fn multi_group_aligned_windows_topology_parses_over_64_cpus() {
        // Two 32-core / 64-thread processor groups (128 logical CPUs total).
        let mut buf = Vec::new();
        for group in 0u16..2 {
            for i in 0u32..32 {
                let mut rec = vec![0u8; 48];
                rec[0..4].copy_from_slice(&0u32.to_le_bytes());
                rec[4..8].copy_from_slice(&48u32.to_le_bytes());
                rec[9] = if group == 0 { 1 } else { 0 };
                rec[30..32].copy_from_slice(&1u16.to_le_bytes());
                let mask = 0b11u64 << (i * 2);
                rec[32..40].copy_from_slice(&mask.to_le_bytes());
                rec[40..42].copy_from_slice(&group.to_le_bytes());
                buf.extend_from_slice(&rec);
            }
        }
        let words: Vec<u64> = buf
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let topo = parse_windows_topology_words(&words, buf.len()).unwrap();
        assert_eq!(topo, CpuTopology { logical_cores: 128, p_cores: 32, e_cores: 32 });
        assert!(topo.is_hybrid());
        assert_eq!(parse_windows_topology_words(&words, words.len() * 8 + 8), None);
        assert_eq!(parse_windows_topology_words(&words, 0), None);
    }

    #[test]
    fn disjoint_windows_do_not_overlap_and_preserve_boundary_pressure_transitions() {
        let topo = CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 };
        let mut proc = PulseProcessor::new(topo, 0, PolicyMode::Observe, 30);

        let mut w1 = None;
        for i in 0..30u32 {
            let sample = FrameSample {
                dt_us: 20_000,
                pressure_level: 0,
                warmup: i == 0,
                ..Default::default()
            };
            w1 = proc.handle(PulseMsg::Frame(sample));
        }
        let r1 = w1.expect("window 1 should emit at frame 30");
        assert_eq!(r1.window_id, 1);
        assert_eq!(r1.window_samples, 30);
        assert_eq!(r1.window_start_frame, 1);
        assert_eq!(r1.window_end_frame, 30);
        assert_eq!(r1.window_mode, "disjoint");
        assert!(r1.warmup);
        assert_eq!(r1.summary.pressure_raises, 0);

        let mut w2 = None;
        for _ in 0..30 {
            let sample = FrameSample {
                dt_us: 50_000,
                pressure_level: 2,
                warmup: false,
                ..Default::default()
            };
            w2 = proc.handle(PulseMsg::Frame(sample));
        }
        let r2 = w2.expect("window 2 should emit at frame 60");
        assert_eq!(r2.window_id, 2);
        assert_eq!(r2.window_samples, 30);
        assert_eq!(r2.window_start_frame, 31);
        assert_eq!(r2.window_end_frame, 60);
        assert_eq!(r2.window_mode, "disjoint");
        assert!(!r2.warmup);
        // Must contain ONLY window 2's frames (50 ms), NOT window 1's 20 ms frames.
        assert_eq!(r2.summary.min_us, 50_000);
        assert_eq!(r2.summary.max_us, 50_000);
        // Pressure raise 0 -> 2 across the window boundary must still be counted!
        assert_eq!(r2.summary.pressure_raises, 1);
        assert_eq!(r1.summary.real_fps, 50.0);
        assert_eq!(r2.summary.real_fps, 20.0);
    }

    #[test]
    fn long_report_windows_retain_every_sample() {
        let topo = CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 };
        let mut proc = PulseProcessor::new(topo, 0, PolicyMode::Observe, 1200);
        let mut report = None;
        for i in 0..1200 {
            report = proc.handle(PulseMsg::Frame(FrameSample {
                dt_us: if i < 600 { 20_000 } else { 60_000 },
                ..Default::default()
            }));
        }
        let report = report.expect("full reporting interval");
        assert_eq!(report.window_samples, 1200);
        assert_eq!((report.window_start_frame, report.window_end_frame), (1, 1200));
        assert_eq!(report.summary.real_fps, 25.0);
        assert_eq!(report.summary.min_us, 20_000);
        assert_eq!(report.summary.max_us, 60_000);
    }
}
