//! EXJIN original runtime subsystems and adaptive performance architecture
//! (GPL-3.0-or-later).
//!
//! Subsystems under `crates/larp-gpu/src/exjin/`:
//! - [`pulse`]: OS CPU topology detection (hybrid P/E cores) and non-blocking
//!   background telemetry/advisory pipeline keeping sorting & logging off `Present`.
//! - [`pacing`]: hysteretic bottleneck classifier and hybrid-CPU worker budget planner.
//! - [`reserve`]: frame-generation-aware adaptive VRAM reserve (no double counting,
//!   scales by backend, multiplier, resolution, and adapter budget).
//! - [`memory_policy`]: fragmentation-first VRAM + physical RAM + commit residency
//!   controller with fence-safe reclamation ordering and `Option` unknown semantics.
//! - [`stream`]: generic priority-based, frame-time-adaptive resource-streaming controller.
//! - [`shader_mgr`]: deduplicated compilation scheduler, RAM admission guard,
//!   compatibility validator, selective corruption recovery, and atomic writer.
//! - [`cadence`]: native vs generated vs displayed frame separation and GPU-saturation guard.
//! - [`telemetry`]: fixed-capacity ring buffer for exact `p50`/`p95`/`p99`/`p99.9`/`max`.
//!
//! All runtime integration hooks remain strictly opt-in under the `EXJIN_` prefix
//! (`EXJIN_TELEMETRY=1`, `EXJIN_ADAPTIVE_POLICY=observe|advisory`,
//! `EXJIN_TELEMETRY_WINDOW=N`, `EXJIN_RAM_SAMPLE_MS=N`), leaving default v0.1.9
//! behavior, shader files, and `v0.7.2` cache identities completely unchanged.

pub mod cadence;
pub mod memory_policy;
pub mod pacing;
pub mod pulse;
pub mod reserve;
pub mod shader_mgr;
pub mod stream;
pub mod telemetry;

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use cadence::{CadenceReport, CadenceSample, CadenceTracker, PredictionMode};
pub use memory_policy::{
    MemoryAction, MemoryConfig, MemoryPolicyController, MemorySample, PressureState, ResidencyZone,
    can_reclaim_after_fence,
};
pub use pacing::{Bottleneck, CpuTopology, PacingController, PolicyMode, ScheduleAdvice, Thresholds, WorkerBudgetPlan};
pub use pulse::{PulseMsg, PulseProcessor, PulseProducer, PulseReport, pulse_channel};
pub use reserve::{AdaptiveReserve, FgBackend, FgState, OutputExtent, ReserveDecision, VramSnapshot};
pub use shader_mgr::{CacheHealthTracker, CacheIdentity, CompatVerdict, CompilePriority, CompileScheduler, EntryHealth};
pub use stream::{FrameBudget, PromoteDecision, StreamConfig, StreamController, StreamPriority, StreamRequest};
pub use telemetry::{FrameRing, FrameSample, Summary};

const DEFAULT_REPORT_FRAMES: u64 = 300;
const MIN_REPORT_FRAMES: u64 = 30;
const MAX_REPORT_FRAMES: u64 = 3_600;
const DEFAULT_RAM_SAMPLE_MS: u64 = 1_000;
const PULSE_QUEUE_CAP: usize = 256;

fn parse_bool_opt_in(raw: Option<&str>) -> bool {
    raw.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes" | "observe"))
}

fn parse_report_frames(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(DEFAULT_REPORT_FRAMES, |v| v.clamp(MIN_REPORT_FRAMES, MAX_REPORT_FRAMES))
}

fn parse_ram_sample_ms(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(DEFAULT_RAM_SAMPLE_MS, |v| v.clamp(250, 10_000))
}

/// Whether opt-in per-session telemetry collection (`EXJIN_TELEMETRY=1`) is active.
pub fn telemetry_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        parse_bool_opt_in(std::env::var("EXJIN_TELEMETRY").ok().as_deref())
            || policy_mode() != PolicyMode::Off
    })
}

/// Configured adaptive scheduling policy mode (`EXJIN_ADAPTIVE_POLICY`, default `Off`).
pub fn policy_mode() -> PolicyMode {
    static MODE: OnceLock<PolicyMode> = OnceLock::new();
    *MODE.get_or_init(|| PolicyMode::parse(std::env::var("EXJIN_ADAPTIVE_POLICY").ok().as_deref()))
}

fn report_every_frames() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| parse_report_frames(std::env::var("EXJIN_TELEMETRY_WINDOW").ok().as_deref()))
}

fn ram_sample_interval() -> Duration {
    static D: OnceLock<Duration> = OnceLock::new();
    *D.get_or_init(|| Duration::from_millis(parse_ram_sample_ms(std::env::var("EXJIN_RAM_SAMPLE_MS").ok().as_deref())))
}

/// Detects physical/logical CPU topology including hybrid P/E cores where reported.
pub fn detect_cpu_topology() -> CpuTopology {
    static TOPO: OnceLock<CpuTopology> = OnceLock::new();
    *TOPO.get_or_init(|| {
        let fallback = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
        #[cfg(windows)]
        {
            query_windows_topology().unwrap_or(CpuTopology {
                logical_cores: fallback,
                p_cores: 0,
                e_cores: 0,
            })
        }
        #[cfg(not(windows))]
        {
            pulse::detect_topology_linux_or_fallback(fallback)
        }
    })
}

#[cfg(windows)]
fn query_windows_topology() -> Option<CpuTopology> {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn GetLogicalProcessorInformationEx(
            relationship_type: u32,
            buffer: *mut u8,
            returned_length: *mut u32,
        ) -> i32;
    }
    const RELATION_PROCESSOR_CORE: u32 = 0;
    let mut needed = 0u32;
    // SAFETY: passing null with length 0 queries the required buffer size.
    unsafe { GetLogicalProcessorInformationEx(RELATION_PROCESSOR_CORE, std::ptr::null_mut(), &mut needed) };
    if needed == 0 || needed > 1 << 20 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: `buf` is allocated for `needed` writable bytes.
    let ok = unsafe { GetLogicalProcessorInformationEx(RELATION_PROCESSOR_CORE, buf.as_mut_ptr(), &mut needed) };
    if ok == 0 {
        return None;
    }
    buf.truncate(needed as usize);
    pulse::parse_windows_relation_processor_core(&buf)
}

/// Cached periodic host RAM & commit snapshot (`(ram_free_mb, commit_free_mb)`).
///
/// Unknown/unavailable counters are returned as `None`, never `0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostMemorySnapshot {
    pub ram_free_mb: Option<u32>,
    pub commit_free_mb: Option<u32>,
}

/// Returns a periodically refreshed host RAM/commit snapshot without stalling
/// presentation threads on repeated OS queries.
pub fn cached_host_memory_mb(query: impl FnOnce() -> Option<(u64, u64)>) -> HostMemorySnapshot {
    struct Cache {
        last_at: Option<Instant>,
        value: HostMemorySnapshot,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(Cache { last_at: None, value: HostMemorySnapshot::default() }));
    let Ok(mut guard) = mutex.try_lock() else {
        return HostMemorySnapshot::default();
    };
    let now = Instant::now();
    let stale = guard
        .last_at
        .is_none_or(|prev| now.saturating_duration_since(prev) >= ram_sample_interval());
    if stale {
        guard.last_at = Some(now);
        guard.value = match query() {
            Some((ram_free_bytes, commit_free_bytes)) => HostMemorySnapshot {
                ram_free_mb: Some((ram_free_bytes >> 20).min(u64::from(u32::MAX)) as u32),
                commit_free_mb: Some((commit_free_bytes >> 20).min(u64::from(u32::MAX)) as u32),
            },
            None => HostMemorySnapshot::default(),
        };
    }
    guard.value
}

fn pulse_producer() -> &'static PulseProducer {
    static PROD: OnceLock<PulseProducer> = OnceLock::new();
    PROD.get_or_init(|| {
        let (prod, rx) = pulse_channel(PULSE_QUEUE_CAP);
        let topo = detect_cpu_topology();
        let mode = policy_mode();
        let report_every = report_every_frames();
        let _ = std::thread::Builder::new()
            .name("exjin-pulse".into())
            .spawn(move || {
                let mut processor = PulseProcessor::new(topo, 0, mode, report_every);
                tracing::info!(
                    logical = topo.logical_cores,
                    p_cores = topo.p_cores,
                    e_cores = topo.e_cores,
                    mode = mode.as_str(),
                    report_every,
                    "exjin-pulse: async telemetry thread started"
                );
                while let Ok(msg) = rx.recv() {
                    if let PulseMsg::Shutdown = msg {
                        let _ = processor.handle(msg);
                        break;
                    }
                    if let Some(report) = processor.handle(msg) {
                        if report.mode != PolicyMode::Off {
                            tracing::info!(
                                mode = report.mode.as_str(),
                                advice = ?report.advice,
                                summary = %report.summary.fmt_log_line(),
                                "exjin-pulse: telemetry and scheduling advisory"
                            );
                        } else {
                            tracing::info!(
                                summary = %report.summary.fmt_log_line(),
                                "exjin-pulse: session telemetry summary"
                            );
                        }
                    }
                }
            });
        prod
    })
}

/// Submits one presented frame to the async EXJIN Pulse thread without blocking.
///
/// Sorting, percentile computation, bottleneck classification, and logging all
/// execute off the presentation-critical thread.
pub fn record_frame(sample: FrameSample) {
    if !telemetry_enabled() {
        return;
    }
    let _ = pulse_producer().try_send_frame(sample);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_flags_default_off_and_clamp_intervals() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("false")] {
            assert!(!parse_bool_opt_in(off));
        }
        for on in [Some("1"), Some("on"), Some("TRUE"), Some(" observe ")] {
            assert!(parse_bool_opt_in(on));
        }
        assert_eq!(parse_report_frames(None), DEFAULT_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("5")), MIN_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("99999")), MAX_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("120")), 120);
        assert_eq!(parse_ram_sample_ms(None), DEFAULT_RAM_SAMPLE_MS);
        assert_eq!(parse_ram_sample_ms(Some("10")), 250);
        assert_eq!(parse_ram_sample_ms(Some("99999")), 10_000);
    }

    #[test]
    fn cached_host_memory_returns_none_when_unavailable_and_caches_reads() {
        let mut calls = 0u32;
        let first = cached_host_memory_mb(|| {
            calls += 1;
            Some((6_144u64 << 20, 8_192u64 << 20))
        });
        assert_eq!(first.ram_free_mb, Some(6_144));
        assert_eq!(first.commit_free_mb, Some(8_192));
        let second = cached_host_memory_mb(|| {
            calls += 1;
            None
        });
        assert_eq!(calls, 1);
        assert_eq!(second, first);
    }
}
