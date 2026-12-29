//! EXJIN original runtime subsystems (GPL-3.0-or-later).
//!
//! Houses opt-in, independently testable modules introduced in EXJIN v0.1.10:
//! - [`telemetry`]: fixed-capacity ring buffer for exact `p50`/`p95`/`p99`/`max`,
//!   jitter, stall counts, wait shares, and memory-pressure transitions.
//! - [`pacing`]: hysteretic bottleneck analyzer and hybrid-CPU worker budget planner.
//! - [`memory_policy`]: fragmentation-first VRAM + RAM headroom residency controller.
//!
//! All runtime integration hooks remain strictly opt-in (`EXJIN_TELEMETRY=1`,
//! `EXJIN_ADAPTIVE_POLICY=observe|advisory`) so default v0.1.9 behavior and all
//! shader/pipeline cache identities are preserved unchanged.

pub mod memory_policy;
pub mod pacing;
pub mod telemetry;

use std::sync::{Mutex, OnceLock};

pub use memory_policy::{MemoryAction, MemoryConfig, MemoryPolicyController, MemorySample, PressureState, ResidencyZone};
pub use pacing::{Bottleneck, CpuTopology, PacingController, PolicyMode, ScheduleAdvice, Thresholds, WorkerBudgetPlan};
pub use telemetry::{FrameRing, FrameSample, Summary};

const DEFAULT_REPORT_FRAMES: u64 = 300;
const MIN_REPORT_FRAMES: u64 = 30;
const MAX_REPORT_FRAMES: u64 = 3_600;

fn parse_bool_opt_in(raw: Option<&str>) -> bool {
    raw.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes" | "observe"))
}

fn parse_report_frames(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(DEFAULT_REPORT_FRAMES, |v| v.clamp(MIN_REPORT_FRAMES, MAX_REPORT_FRAMES))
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

struct SessionState {
    ring: FrameRing,
    pacing: PacingController,
    since_report: u64,
}

fn session() -> &'static Mutex<SessionState> {
    static STATE: OnceLock<Mutex<SessionState>> = OnceLock::new();
    STATE.get_or_init(|| {
        let logical = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
        let plan = pacing::plan_worker_budget(
            CpuTopology { logical_cores: logical, p_cores: 0, e_cores: 0 },
            0,
        );
        Mutex::new(SessionState {
            ring: FrameRing::new(telemetry::DEFAULT_CAPACITY),
            pacing: PacingController::new(Thresholds::default(), plan),
            since_report: 0,
        })
    })
}

/// Records one presented frame into the opt-in EXJIN session ring.
///
/// Uses `try_lock` so telemetry never blocks presentation on contention.
pub fn record_frame(sample: FrameSample) {
    if !telemetry_enabled() {
        return;
    }
    let Ok(mut state) = session().try_lock() else {
        return;
    };
    state.ring.push(sample);
    state.since_report = state.since_report.saturating_add(1);
    if state.since_report < report_every_frames() {
        return;
    }
    state.since_report = 0;
    let summary = state.ring.summarize();
    let mode = policy_mode();
    if mode != PolicyMode::Off {
        let advice = state.pacing.observe(&summary);
        tracing::info!(
            mode = mode.as_str(),
            bottleneck = ?state.pacing.confirmed(),
            advice = ?advice,
            summary = %summary.fmt_log_line(),
            "exjin: session telemetry and scheduling advisory"
        );
    } else {
        tracing::info!(
            summary = %summary.fmt_log_line(),
            "exjin: session telemetry summary"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_flags_default_off_and_clamp_window() {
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
    }
}
