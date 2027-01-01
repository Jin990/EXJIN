//! EXJIN original frame-pacing bottleneck analyzer and opt-in scheduling policy
//! (GPL-3.0-or-later).
//!
//! Consumes [`Summary`] snapshots from [`super::telemetry`] to classify the
//! active bottleneck with hysteresis and emit bounded, reversible scheduling
//! advice across both homogeneous and hybrid P/E CPUs.
//!
//! By default the policy runs in [`PolicyMode::Off`] and never silently alters
//! upstream threading, graphics presets, or visual quality.

use super::telemetry::Summary;

/// Runtime mode for `EXJIN_ADAPTIVE_POLICY`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PolicyMode {
    /// Disabled (default).
    #[default]
    Off,
    /// Classify bottlenecks and log recommendations without modifying state.
    Observe,
    /// Track active advisory recommendations for controlled A/B experiments.
    Advisory,
}

impl PolicyMode {
    /// Parses `EXJIN_ADAPTIVE_POLICY` strictly; unknown values stay `Off`.
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("observe" | "log" | "1") => Self::Observe,
            Some("advisory" | "advise" | "auto") => Self::Advisory,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Observe => "observe",
            Self::Advisory => "advisory",
        }
    }
}

/// Active frame-pacing mode controlled by `EXJIN_FRAME_PACING_MODE` (restart required).
/// Every exposed mode maps directly to verified runtime consumers in `frame.rs` and `host.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FramePacingMode {
    /// Preserve ordinary presentation baseline and swap-chain options;
    /// yield optional holds while an effective FG backend or Reflex limiter owns presentation.
    #[default]
    Default,
    /// Consistent frame delivery via blocking-flip `Pacer` + `LARP_PRESENT_GATE`,
    /// yielding automatically when FG or `LARP_SL_REFLEX_LIMIT` owns the flip.
    Balanced,
    /// Minimum queueing: disables blocking-flip hold and present-gate split reserve,
    /// and hints 2 flip-model swap-chain buffers when neither Streamline nor
    /// `LARP_SWAPCHAIN_BUFFERS` overrides it.
    LowLatency,
    /// Experimental adaptive: actively yields blocking-flip holding while `exjin-pulse`
    /// confirms `PresentBound` or `GpuBound`, and restores it when `Balanced`.
    /// Falls back cleanly to `Default` if telemetry is disabled.
    Adaptive,
}

impl FramePacingMode {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("balanced" | "smooth") => Self::Balanced,
            Some("low_latency" | "low-latency" | "lowlatency" | "ll") => Self::LowLatency,
            Some("adaptive" | "experimental_adaptive" | "experimental") => Self::Adaptive,
            _ => Self::Default,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Balanced => "balanced",
            Self::LowLatency => "low_latency",
            Self::Adaptive => "adaptive",
        }
    }
}

/// Single explicit owner of frame-presentation pacing/limiting.
/// Prevents redundant stacked waits across engine flip pacer, present gate,
/// DXGI VSync hold, Frame Generation proxy, and Reflex limiter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LimiterOwner {
    #[default]
    None,
    EngineFlipPacer,
    DxgiVsync,
    XessFgProxy,
    DlssFgPacer,
    ReflexLimit,
    AdaptiveYield,
}

impl LimiterOwner {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::EngineFlipPacer => "engine_flip_pacer",
            Self::DxgiVsync => "dxgi_vsync",
            Self::XessFgProxy => "xess_fg_proxy",
            Self::DlssFgPacer => "dlss_fg_pacer",
            Self::ReflexLimit => "reflex_limit",
            Self::AdaptiveYield => "adaptive_yield",
        }
    }
}

/// Active EXJIN Flow deadline-prediction and spike-recovery state machine.
/// Tracks sustainable native frame time using EWMA + bounded absolute deviation
/// margin without imposing any artificial lower native FPS cap.
#[derive(Clone, Debug)]
pub struct FlowScheduler {
    ewma_us: Option<f64>,
    mad_us: f64,
    calm_streak: u32,
    spike_active: bool,
    recover_calm_frames: u32,
}

impl Default for FlowScheduler {
    fn default() -> Self {
        Self::new(6)
    }
}

impl FlowScheduler {
    pub fn new(recover_calm_frames: u32) -> Self {
        Self {
            ewma_us: None,
            mad_us: 0.0,
            calm_streak: 0,
            spike_active: false,
            recover_calm_frames: recover_calm_frames.max(1),
        }
    }

    /// Resets learned timing after device loss, mode switch, or prolonged stall.
    pub fn reset(&mut self) {
        self.ewma_us = None;
        self.mad_us = 0.0;
        self.calm_streak = 0;
        self.spike_active = false;
    }

    /// Observes one native frame interval (`dt_us`) and returns the sustainable
    /// deadline estimate (microseconds, `None` on invalid `0` interval).
    /// Strictly informational/backpressure-oriented — never lowers target FPS.
    pub fn observe_native_frame(&mut self, dt_us: u32) -> Option<f64> {
        if dt_us == 0 {
            return None;
        }
        let sample = f64::from(dt_us);
        // Clamp extreme pause outliers (> 500 ms) from poisoning steady-state EWMA.
        let bounded = sample.min(500_000.0);
        match self.ewma_us {
            None => {
                self.ewma_us = Some(bounded);
                self.mad_us = 0.0;
                self.spike_active = false;
                self.calm_streak = 0;
            }
            Some(prev) => {
                let abs_err = (bounded - prev).abs();
                let is_spike = sample >= (prev * 1.45).max(prev + 12_000.0);
                if is_spike {
                    self.spike_active = true;
                    self.calm_streak = 0;
                } else if self.spike_active {
                    self.calm_streak = self.calm_streak.saturating_add(1);
                    if self.calm_streak >= self.recover_calm_frames {
                        self.spike_active = false;
                    }
                }
                // Asymmetric smoothing: react moderately to sustained slowdown,
                // keep single spikes from permanently inflating deadlines.
                let alpha = if is_spike { 0.05 } else { 0.15 };
                self.ewma_us = Some(prev + alpha * (bounded - prev));
                self.mad_us = self.mad_us + 0.12 * (abs_err.min(40_000.0) - self.mad_us);
            }
        }
        self.deadline_us()
    }

    /// Sustainable frame deadline estimate (`EWMA + bounded 1.5*MAD`), never capped below native pace.
    pub fn deadline_us(&self) -> Option<f64> {
        let ewma = self.ewma_us?;
        let margin = (self.mad_us * 1.5).min(12_000.0);
        Some(ewma + margin)
    }

    pub fn spike_active(&self) -> bool {
        self.spike_active
    }
}

/// Returns true when secondary DXGI `WaitForVBlank` flip draining would duplicate
/// an active Frame Generation proxy or Reflex limiter wait.
/// Preserve baseline draining for Default and Adaptive without telemetry.
pub fn skip_drain_flips(
    mode: FramePacingMode,
    fg_owns_flip: bool,
    sl_reflex_limit: bool,
    telemetry_active: bool,
) -> bool {
    match mode {
        FramePacingMode::Default => false,
        FramePacingMode::Adaptive if !telemetry_active => false,
        _ => fg_owns_flip || sl_reflex_limit,
    }
}

/// Effective runtime controls computed for one frame or swap-chain creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacingControls {
    pub allow_adaptive_flip: bool,
    pub allow_present_gate: bool,
    /// Optional swap-chain buffer hint (`[2, 4]`), applied only when
    /// `LARP_SWAPCHAIN_BUFFERS` and Streamline do not override buffer depth.
    pub swapchain_buffers_hint: Option<u32>,
    pub owner: LimiterOwner,
    pub effective: &'static str,
}

/// Encodes an effective frame-pacing state string into a compact byte for lock-free publication.
pub fn effective_code(effective: &str) -> u8 {
    match effective {
        "baseline" => 1,
        "flip_pacer" => 2,
        "low_latency_direct" => 3,
        "adaptive_balanced" => 4,
        "adaptive_base_off" => 5,
        "adaptive_hold_yielded" => 6,
        "yielded_to_fg" => 7,
        "yielded_to_reflex_limit" => 8,
        "fallback_missing_telemetry" => 9,
        "fallback_stale_telemetry" => 10,
        _ => 0,
    }
}

/// Decodes a compact effective frame-pacing state byte back to its canonical string.
pub fn effective_from_code(code: u8) -> &'static str {
    match code {
        1 => "baseline",
        2 => "flip_pacer",
        3 => "low_latency_direct",
        4 => "adaptive_balanced",
        5 => "adaptive_base_off",
        6 => "adaptive_hold_yielded",
        7 => "yielded_to_fg",
        8 => "yielded_to_reflex_limit",
        9 => "fallback_missing_telemetry",
        10 => "fallback_stale_telemetry",
        _ => "unobserved",
    }
}

/// Resolves active limiter ownership and prevents conflicting dual-limiter stacking
/// across NVIDIA/AMD/Intel, Frame Generation backends, present gate, and `LARP_SL_REFLEX_LIMIT`.
///
/// In `Balanced` and `Adaptive` modes, when an external FG proxy or Reflex limiter owns
/// presentation pacing, **both** `allow_adaptive_flip` and `allow_present_gate` yield so
/// EXJIN Flow never stacks a redundant wait ahead of `Present()` / `xell_sleep()`.
/// Default preserves baseline controls for plain presentation, but yields its
/// optional holds to effective external frame generation or an active Reflex limiter. The native frame cap
/// and the external backend's own latency and presentation calls are untouched.
pub fn resolve_pacing_controls(
    mode: FramePacingMode,
    base_adaptive: bool,
    base_gate: bool,
    fg_owns_flip: bool,
    sl_reflex_limit: bool,
    adaptive_suppress_hold: bool,
    telemetry_active: bool,
) -> PacingControls {
    match mode {
        FramePacingMode::Default if fg_owns_flip => PacingControls {
            // XeSS and other effective generators already own presentation.
            // Do not arm the optional second-stage gate in front of the proxy
            // (also during a transient generated 1x frame). Never require
            // telemetry or Experimental policy for this ownership decision.
            allow_adaptive_flip: false,
            allow_present_gate: false,
            swapchain_buffers_hint: None,
            owner: LimiterOwner::XessFgProxy,
            effective: "yielded_to_fg",
        },
        FramePacingMode::Default if sl_reflex_limit => PacingControls {
            // The caller supplies reflex::sl_limit_active(), not merely a
            // preference. Do not stack optional holds in front of this limiter.
            allow_adaptive_flip: false,
            allow_present_gate: false,
            swapchain_buffers_hint: None,
            owner: LimiterOwner::ReflexLimit,
            effective: "yielded_to_reflex_limit",
        },
        FramePacingMode::Default => PacingControls {
            allow_adaptive_flip: base_adaptive,
            allow_present_gate: base_gate,
            swapchain_buffers_hint: None,
            owner: if base_adaptive {
                LimiterOwner::EngineFlipPacer
            } else {
                LimiterOwner::None
            },
            effective: "baseline",
        },
        FramePacingMode::Balanced => {
            if fg_owns_flip {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: false,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::XessFgProxy,
                    effective: "yielded_to_fg",
                }
            } else if sl_reflex_limit {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: false,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::ReflexLimit,
                    effective: "yielded_to_reflex_limit",
                }
            } else {
                PacingControls {
                    allow_adaptive_flip: true,
                    allow_present_gate: true,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::EngineFlipPacer,
                    effective: "flip_pacer",
                }
            }
        }
        FramePacingMode::LowLatency => PacingControls {
            allow_adaptive_flip: false,
            allow_present_gate: false,
            swapchain_buffers_hint: Some(2),
            owner: if fg_owns_flip {
                LimiterOwner::XessFgProxy
            } else if sl_reflex_limit {
                LimiterOwner::ReflexLimit
            } else {
                LimiterOwner::None
            },
            effective: "low_latency_direct",
        },
        FramePacingMode::Adaptive => {
            if !telemetry_active {
                // Keep both the baseline behavior and the actual limiter owner.
                let mut baseline = resolve_pacing_controls(
                    FramePacingMode::Default,
                    base_adaptive,
                    base_gate,
                    fg_owns_flip,
                    sl_reflex_limit,
                    false,
                    false,
                );
                baseline.effective = "fallback_missing_telemetry";
                baseline
            } else if fg_owns_flip {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: false,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::XessFgProxy,
                    effective: "yielded_to_fg",
                }
            } else if sl_reflex_limit {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: false,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::ReflexLimit,
                    effective: "yielded_to_reflex_limit",
                }
            } else if adaptive_suppress_hold {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: false,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::AdaptiveYield,
                    effective: "adaptive_hold_yielded",
                }
            } else if !base_adaptive {
                PacingControls {
                    allow_adaptive_flip: false,
                    allow_present_gate: base_gate,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::None,
                    effective: "adaptive_base_off",
                }
            } else {
                PacingControls {
                    allow_adaptive_flip: true,
                    allow_present_gate: base_gate,
                    swapchain_buffers_hint: None,
                    owner: LimiterOwner::EngineFlipPacer,
                    effective: "adaptive_balanced",
                }
            }
        }
    }
}

/// Identifies the largest measured wait associated with `>=50 ms` frame spikes in a window.
/// Returns `"unknown"` when no spikes occurred or all wait timings are zero.
pub fn dominant_spike_cause(summary: &Summary) -> &'static str {
    if summary.stalls_50ms == 0 {
        return "none";
    }
    let candidates = [
        ("gpu_wait", summary.avg_gpu_wait_us),
        ("present", summary.avg_present_us),
        ("pso_wait", summary.avg_pso_wait_us),
        ("residency", summary.avg_residency_us),
        ("thin_inline", summary.avg_thin_inline_us),
        ("thin_sleep", summary.avg_thin_sleep_us),
        ("prep", summary.avg_prep_us),
    ];
    let mut best = ("unknown", 0.0f64);
    for (name, val) in candidates {
        if val > best.1 {
            best = (name, val);
        }
    }
    best.0
}

/// Primary bottleneck inferred from a telemetry window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bottleneck {
    #[default]
    Balanced,
    /// Deferred command-list work running inline on the submitting thread dominates.
    DeferredInlineBound,
    /// Waiting/sleeping on deferred translation workers dominates.
    DeferredSleepBound,
    /// Both inline translation and worker sleep contribute materially.
    DeferredMixedBound,
    /// Explicit CPU waits on GPU completion dominate.
    GpuBound,
    /// Swap-chain / frame-generator presentation wait dominates.
    PresentBound,
    /// Texture residency maintenance or PSO waits dominate.
    ResidencyStall,
}

/// Bounded, hardware-agnostic CPU topology description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTopology {
    pub logical_cores: u32,
    /// Performance cores, if hybrid layout is known (0 when unknown/homogeneous).
    pub p_cores: u32,
    /// Efficiency cores, if hybrid layout is known (0 when unknown/homogeneous).
    pub e_cores: u32,
}

impl CpuTopology {
    pub fn is_hybrid(self) -> bool {
        self.p_cores > 0 && self.e_cores > 0
    }
}

/// Recommended worker-pool boundaries computed from [`CpuTopology`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerBudgetPlan {
    pub min_workers: u32,
    pub default_workers: u32,
    pub max_workers: u32,
    /// Recommended cap on background/speculative workers while foreground lists wait.
    pub background_cap: u32,
    /// Reserved logical threads kept free for title main thread, driver, and OS.
    pub reserved_threads: u32,
}

/// Computes a bounded worker budget without hardcoding any specific CPU model.
pub fn plan_worker_budget(topo: CpuTopology, current_subrender_workers: u32) -> WorkerBudgetPlan {
    let logical = topo.logical_cores.max(2);
    let reserved = if logical <= 4 {
        2
    } else if logical <= 8 {
        2
    } else {
        3
    };
    let usable = logical.saturating_sub(reserved).max(1);

    let (default_workers, max_workers, background_cap) = if topo.is_hybrid() {
        // On hybrid CPUs avoid starving the submitting P-core or saturating all
        // E-cores with speculative work.
        let p_threads = topo.p_cores.saturating_mul(2).min(logical);
        let base = p_threads.saturating_sub(1).max(2).min(usable);
        let bg = (topo.e_cores / 2).clamp(1, base.max(1));
        (base, usable.min(12), bg)
    } else {
        let base = (usable.saturating_mul(2) / 3).max(2).min(usable);
        let bg = (base / 2).max(1);
        (base, usable.min(12), bg)
    };

    let min_workers = 2u32.min(max_workers);
    let clamped_current = if current_subrender_workers == 0 {
        default_workers
    } else {
        current_subrender_workers.clamp(min_workers, max_workers)
    };

    WorkerBudgetPlan {
        min_workers,
        default_workers: clamped_current.min(max_workers),
        max_workers,
        background_cap,
        reserved_threads: reserved,
    }
}

/// Conservative default `LARP_DEFER_LISTS` recommendation derived from CPU
/// topology and measured hybrid Intel RTX 3050 diagnostics.
///
/// Always defaults to `"0"` (direct translation) on hybrid and <= 12 logical
/// core hosts to avoid `thin_sleep_ms` / `thin_inline_ms` contention, while
/// recommending `"auto"` as the opt-in A/B candidate on larger homogeneous CPUs.
pub fn default_defer_recommendation(topo: CpuTopology) -> &'static str {
    if topo.is_hybrid() || topo.logical_cores <= 12 {
        "0"
    } else {
        "auto"
    }
}

/// Bounded scheduling recommendation produced by [`PacingController`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleAdvice {
    KeepDefault,
    /// Suggest offloading inline deferred list work onto more translator workers.
    ConsiderInlineOffload { target_workers: u32, reason: &'static str },
    /// Suggest capping speculative background workers during foreground waits.
    YieldBackgroundWork { max_bg_workers: u32, reason: &'static str },
    /// Suggest trimming worker contention when sleep waits grow on smaller pools.
    LowerCpuContention { target_workers: u32, reason: &'static str },
    /// Suggest capping per-frame streaming texture upgrades during residency spikes.
    ReduceStreamingBurst { max_upgrades_per_frame: u32, reason: &'static str },
    /// Frame pacing is GPU- or present-bound; CPU worker changes are unlikely to help.
    InspectGpuOrPresent { bottleneck: Bottleneck, reason: &'static str },
}

/// Thresholds controlling bottleneck classification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    /// Minimum frames in a summary window before reacting.
    pub min_frames: usize,
    /// Minimum average frame interval (us) considered slow enough to classify.
    pub slow_frame_us: f64,
    /// Share of mean frame interval required to classify deferred inline work.
    pub inline_share: f64,
    /// Share of mean frame interval required to classify deferred sleep waits.
    pub sleep_share: f64,
    /// Share of mean frame interval required to classify GPU wait bound.
    pub gpu_share: f64,
    /// Share of mean frame interval required to classify presentation wait bound.
    pub present_share: f64,
    /// Share or average microseconds required to classify residency/PSO stalls.
    pub residency_share: f64,
    pub residency_avg_us: f64,
    /// Consecutive windows required to confirm a new bottleneck.
    pub confirm_windows: u32,
    /// Minimum windows to hold a confirmed advice change before switching again.
    pub cooldown_windows: u32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            min_frames: 15,
            slow_frame_us: 25_000.0,
            inline_share: 0.22,
            sleep_share: 0.18,
            gpu_share: 0.35,
            present_share: 0.35,
            residency_share: 0.12,
            residency_avg_us: 4_000.0,
            confirm_windows: 3,
            cooldown_windows: 2,
        }
    }
}

/// Classifies the single-window bottleneck without hysteresis.
pub fn classify(summary: &Summary, t: &Thresholds) -> Bottleneck {
    if summary.frames < t.min_frames || summary.mean_us < t.slow_frame_us {
        return Bottleneck::Balanced;
    }
    if summary.residency_share >= t.residency_share || summary.avg_residency_us >= t.residency_avg_us
        || summary.avg_pso_wait_us >= t.residency_avg_us
    {
        return Bottleneck::ResidencyStall;
    }
    let inline_hot = summary.inline_share >= t.inline_share;
    let sleep_hot = summary.sleep_share >= t.sleep_share;
    if inline_hot && sleep_hot {
        return Bottleneck::DeferredMixedBound;
    }
    if inline_hot {
        return Bottleneck::DeferredInlineBound;
    }
    if sleep_hot {
        return Bottleneck::DeferredSleepBound;
    }
    if summary.gpu_share >= t.gpu_share {
        return Bottleneck::GpuBound;
    }
    if summary.present_share >= t.present_share {
        return Bottleneck::PresentBound;
    }
    Bottleneck::Balanced
}

/// Stateful, hysteretic frame-pacing controller.
pub struct PacingController {
    thresholds: Thresholds,
    plan: WorkerBudgetPlan,
    confirmed: Bottleneck,
    candidate: Bottleneck,
    candidate_streak: u32,
    cooldown: u32,
    last_advice: ScheduleAdvice,
    cancelled: bool,
    transitions: u64,
}

impl PacingController {
    pub fn new(thresholds: Thresholds, plan: WorkerBudgetPlan) -> Self {
        Self {
            thresholds,
            plan,
            confirmed: Bottleneck::Balanced,
            candidate: Bottleneck::Balanced,
            candidate_streak: 0,
            cooldown: 0,
            last_advice: ScheduleAdvice::KeepDefault,
            cancelled: false,
            transitions: 0,
        }
    }

    pub fn confirmed(&self) -> Bottleneck {
        self.confirmed
    }

    pub fn last_advice(&self) -> ScheduleAdvice {
        self.last_advice
    }

    pub fn transitions(&self) -> u64 {
        self.transitions
    }

    /// Cancels pending evaluation cleanly (e.g., during shutdown or preset swap).
    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.candidate = self.confirmed;
        self.candidate_streak = 0;
    }

    pub fn resume(&mut self) {
        self.cancelled = false;
    }

    /// Evaluates one telemetry summary and returns the current bounded advice.
    pub fn observe(&mut self, summary: &Summary) -> ScheduleAdvice {
        if self.cancelled {
            return ScheduleAdvice::KeepDefault;
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return self.last_advice;
        }

        let observed = classify(summary, &self.thresholds);
        if observed == self.confirmed {
            self.candidate = observed;
            self.candidate_streak = 0;
            return self.last_advice;
        }

        if observed == self.candidate {
            self.candidate_streak = self.candidate_streak.saturating_add(1);
        } else {
            self.candidate = observed;
            self.candidate_streak = 1;
        }

        if self.candidate_streak >= self.thresholds.confirm_windows.max(1) {
            self.confirmed = observed;
            self.candidate_streak = 0;
            self.cooldown = self.thresholds.cooldown_windows;
            self.transitions = self.transitions.saturating_add(1);
            self.last_advice = self.advice_for(observed, summary);
        }
        self.last_advice
    }

    fn advice_for(&self, bottleneck: Bottleneck, summary: &Summary) -> ScheduleAdvice {
        match bottleneck {
            Bottleneck::Balanced => ScheduleAdvice::KeepDefault,
            Bottleneck::DeferredInlineBound => {
                let target = self
                    .plan
                    .default_workers
                    .saturating_add(1)
                    .min(self.plan.max_workers);
                ScheduleAdvice::ConsiderInlineOffload {
                    target_workers: target,
                    reason: "deferred inline translation dominates frame time; test LARP_DEFER_LISTS=auto or higher worker budget",
                }
            }
            Bottleneck::DeferredSleepBound => ScheduleAdvice::YieldBackgroundWork {
                max_bg_workers: self.plan.background_cap,
                reason: "worker sleep waits dominate; cap speculative background work before increasing threads",
            },
            Bottleneck::DeferredMixedBound => {
                if self.plan.default_workers < self.plan.max_workers {
                    ScheduleAdvice::YieldBackgroundWork {
                        max_bg_workers: self.plan.background_cap,
                        reason: "both inline translation and worker sleep are high; protect foreground lists and compare LARP_DEFER_LISTS=0 vs auto",
                    }
                } else {
                    let target = self.plan.default_workers.saturating_sub(1).max(self.plan.min_workers);
                    ScheduleAdvice::LowerCpuContention {
                        target_workers: target,
                        reason: "mixed inline+sleep stalls at max workers; step down to reduce scheduler contention",
                    }
                }
            }
            Bottleneck::ResidencyStall => {
                let burst = if summary.avg_card_copies > 32.0 { 4 } else { 8 };
                ScheduleAdvice::ReduceStreamingBurst {
                    max_upgrades_per_frame: burst,
                    reason: "residency or PSO waits spiked; limit per-frame texture upgrade burst",
                }
            }
            Bottleneck::GpuBound => ScheduleAdvice::InspectGpuOrPresent {
                bottleneck,
                reason: "GPU completion wait dominates; CPU worker changes will not raise real FPS",
            },
            Bottleneck::PresentBound => ScheduleAdvice::InspectGpuOrPresent {
                bottleneck,
                reason: "swap-chain/present wait dominates; inspect frame generation pacing and Reflex/VSync",
            },
        }
    }

    pub fn reset(&mut self) {
        self.confirmed = Bottleneck::Balanced;
        self.candidate = Bottleneck::Balanced;
        self.candidate_streak = 0;
        self.cooldown = 0;
        self.last_advice = ScheduleAdvice::KeepDefault;
        self.cancelled = false;
        self.transitions = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_summary(mean_us: f64, inline: f64, sleep: f64, gpu: f64, present: f64) -> Summary {
        Summary {
            frames: 30,
            mean_us,
            inline_share: inline,
            sleep_share: sleep,
            gpu_share: gpu,
            present_share: present,
            ..Summary::default()
        }
    }

    #[test]
    fn policy_mode_is_strictly_opt_in() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("invalid")] {
            assert_eq!(PolicyMode::parse(off), PolicyMode::Off);
        }
        assert_eq!(PolicyMode::parse(Some("observe")), PolicyMode::Observe);
        assert_eq!(PolicyMode::parse(Some("ADVISORY")), PolicyMode::Advisory);
        assert_eq!(PolicyMode::parse(Some("auto")), PolicyMode::Advisory);
    }

    #[test]
    fn worker_budget_adapts_to_hybrid_and_homogeneous_cpus() {
        // Hybrid 4P+8E = 12 logical (e.g. mobile laptop class).
        let hybrid = plan_worker_budget(
            CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 },
            5,
        );
        assert_eq!(hybrid.reserved_threads, 3);
        assert_eq!(hybrid.max_workers, 9);
        assert_eq!(hybrid.default_workers, 5);
        assert_eq!(hybrid.background_cap, 4);

        // Homogeneous 16-core/32-thread desktop CPU.
        let desktop = plan_worker_budget(
            CpuTopology { logical_cores: 32, p_cores: 0, e_cores: 0 },
            0,
        );
        assert_eq!(desktop.max_workers, 12);
        assert!(desktop.default_workers >= 2 && desktop.default_workers <= 12);

        // Small 4-core CPU stays safe and bounded.
        let small = plan_worker_budget(
            CpuTopology { logical_cores: 4, p_cores: 0, e_cores: 0 },
            16,
        );
        assert_eq!(small.min_workers, 2);
        assert_eq!(small.max_workers, 2);
        assert_eq!(small.default_workers, 2);
    }

    #[test]
    fn v019_rtx3050_profile_classifies_deferred_mixed_with_hysteresis_and_cooldown() {
        let plan = plan_worker_budget(
            CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 },
            5,
        );
        let mut ctrl = PacingController::new(Thresholds::default(), plan);
        let mixed = mk_summary(98_000.0, 0.28, 0.21, 0.04, 0.10);

        // Requires 3 consecutive windows before transitioning.
        assert_eq!(ctrl.observe(&mixed), ScheduleAdvice::KeepDefault);
        assert_eq!(ctrl.observe(&mixed), ScheduleAdvice::KeepDefault);
        let advice = ctrl.observe(&mixed);
        assert_eq!(ctrl.confirmed(), Bottleneck::DeferredMixedBound);
        assert!(matches!(advice, ScheduleAdvice::YieldBackgroundWork { max_bg_workers: 4, .. }));
        assert_eq!(ctrl.transitions(), 1);

        // Transient GPU spike during cooldown does not flap advice.
        let gpu = mk_summary(80_000.0, 0.05, 0.02, 0.55, 0.05);
        assert!(matches!(ctrl.observe(&gpu), ScheduleAdvice::YieldBackgroundWork { .. }));
        assert!(matches!(ctrl.observe(&gpu), ScheduleAdvice::YieldBackgroundWork { .. }));

        // Cancellation stops updates cleanly without losing confirmed history.
        ctrl.cancel();
        assert_eq!(ctrl.observe(&gpu), ScheduleAdvice::KeepDefault);
        ctrl.resume();
        ctrl.observe(&gpu);
        ctrl.observe(&gpu);
        assert!(matches!(ctrl.observe(&gpu), ScheduleAdvice::InspectGpuOrPresent { bottleneck: Bottleneck::GpuBound, .. }));
    }

    #[test]
    fn residency_inline_sleep_and_present_classifications() {
        let t = Thresholds::default();
        assert_eq!(classify(&mk_summary(16_000.0, 0.5, 0.5, 0.0, 0.0), &t), Bottleneck::Balanced);
        assert_eq!(classify(&mk_summary(50_000.0, 0.30, 0.05, 0.1, 0.1), &t), Bottleneck::DeferredInlineBound);
        assert_eq!(classify(&mk_summary(50_000.0, 0.05, 0.25, 0.1, 0.1), &t), Bottleneck::DeferredSleepBound);
        assert_eq!(classify(&mk_summary(50_000.0, 0.05, 0.05, 0.05, 0.45), &t), Bottleneck::PresentBound);
        let mut res = mk_summary(50_000.0, 0.05, 0.05, 0.05, 0.05);
        res.avg_residency_us = 6_000.0;
        assert_eq!(classify(&res, &t), Bottleneck::ResidencyStall);
    }

    #[test]
    fn flicker_resets_streak_and_small_window_is_ignored() {
        let plan = plan_worker_budget(
            CpuTopology { logical_cores: 8, p_cores: 0, e_cores: 0 },
            4,
        );
        let mut ctrl = PacingController::new(Thresholds::default(), plan);
        let inline = mk_summary(60_000.0, 0.35, 0.02, 0.05, 0.05);
        let ok = mk_summary(60_000.0, 0.05, 0.05, 0.10, 0.10);
        let tiny = Summary { frames: 3, ..inline };
        assert_eq!(ctrl.observe(&tiny), ScheduleAdvice::KeepDefault);
        assert_eq!(ctrl.observe(&inline), ScheduleAdvice::KeepDefault);
        assert_eq!(ctrl.observe(&ok), ScheduleAdvice::KeepDefault);
        assert_eq!(ctrl.observe(&inline), ScheduleAdvice::KeepDefault);
        assert_eq!(ctrl.confirmed(), Bottleneck::Balanced);
        assert_eq!(ctrl.transitions(), 0);
    }

    #[test]
    fn default_defer_recommendation_prefers_direct_on_hybrid_cpus() {
        assert_eq!(
            default_defer_recommendation(CpuTopology { logical_cores: 12, p_cores: 4, e_cores: 8 }),
            "0"
        );
        assert_eq!(
            default_defer_recommendation(CpuTopology { logical_cores: 12, p_cores: 0, e_cores: 0 }),
            "0"
        );
        assert_eq!(
            default_defer_recommendation(CpuTopology { logical_cores: 32, p_cores: 0, e_cores: 0 }),
            "auto"
        );
    }

    #[test]
    fn frame_pacing_mode_and_conflict_resolution() {
        assert_eq!(FramePacingMode::parse(None), FramePacingMode::Default);
        assert_eq!(FramePacingMode::parse(Some("invalid")), FramePacingMode::Default);
        assert_eq!(FramePacingMode::parse(Some("Balanced")), FramePacingMode::Balanced);
        assert_eq!(FramePacingMode::parse(Some("low-latency")), FramePacingMode::LowLatency);
        assert_eq!(FramePacingMode::parse(Some("low_latency")), FramePacingMode::LowLatency);
        assert_eq!(FramePacingMode::parse(Some("adaptive")), FramePacingMode::Adaptive);

        // Default preserves upstream flags when ordinary presentation owns pacing.
        let def = resolve_pacing_controls(FramePacingMode::Default, true, false, false, false, true, true);
        assert_eq!((def.allow_adaptive_flip, def.allow_present_gate, def.swapchain_buffers_hint), (true, false, None));
        assert_eq!(def.effective, "baseline");
        // Default and telemetry-free fallback must not arm a second gate in
        // front of effective FG. Loss or disable of the proxy restores native
        // baseline settings; explicit policy and telemetry do not change this.
        for telemetry in [false, true] {
            for reflex in [false, true] {
                let fg = resolve_pacing_controls(
                    FramePacingMode::Default, true, true, true, reflex, false, telemetry,
                );
                assert_eq!((fg.allow_adaptive_flip, fg.allow_present_gate, fg.swapchain_buffers_hint),
                    (false, false, None));
                assert_eq!((fg.owner, fg.effective), (LimiterOwner::XessFgProxy, "yielded_to_fg"));
                let plain = resolve_pacing_controls(
                    FramePacingMode::Default, true, true, false, reflex, false, telemetry,
                );
                assert_eq!((plain.allow_adaptive_flip, plain.allow_present_gate), (!reflex, !reflex));
                assert_eq!((plain.owner, plain.effective), if reflex {
                    (LimiterOwner::ReflexLimit, "yielded_to_reflex_limit")
                } else {
                    (LimiterOwner::EngineFlipPacer, "baseline")
                });
            }
        }

        // Balanced enables flip pacer + gate, but yields BOTH to FG or LARP_SL_REFLEX_LIMIT.
        let bal = resolve_pacing_controls(FramePacingMode::Balanced, false, false, false, false, false, true);
        assert_eq!((bal.allow_adaptive_flip, bal.allow_present_gate, bal.owner, bal.effective), (true, true, LimiterOwner::EngineFlipPacer, "flip_pacer"));
        let bal_fg = resolve_pacing_controls(FramePacingMode::Balanced, true, true, true, false, false, true);
        assert!(!bal_fg.allow_adaptive_flip);
        assert!(!bal_fg.allow_present_gate);
        assert_eq!(bal_fg.owner, LimiterOwner::XessFgProxy);
        assert_eq!(bal_fg.effective, "yielded_to_fg");
        let bal_rl = resolve_pacing_controls(FramePacingMode::Balanced, true, true, false, true, false, true);
        assert!(!bal_rl.allow_adaptive_flip);
        assert!(!bal_rl.allow_present_gate);
        assert_eq!(bal_rl.owner, LimiterOwner::ReflexLimit);
        assert_eq!(bal_rl.effective, "yielded_to_reflex_limit");
        assert!(!skip_drain_flips(FramePacingMode::Default, true, true, true));
        assert!(!skip_drain_flips(FramePacingMode::Default, true, false, true));
        assert!(!skip_drain_flips(FramePacingMode::Default, false, true, true));
        assert!(skip_drain_flips(FramePacingMode::Balanced, true, false, true));
        assert!(skip_drain_flips(FramePacingMode::Balanced, false, true, true));
        assert!(!skip_drain_flips(FramePacingMode::Balanced, false, false, true));
        assert!(skip_drain_flips(FramePacingMode::Adaptive, true, false, true));
        assert!(skip_drain_flips(FramePacingMode::LowLatency, false, true, true));

        // Without telemetry Adaptive must match Default, including flip drain and
        // truthful owner reporting for all combinations of baseline flags and limiters.
        for base_adaptive in [false, true] {
            for base_gate in [false, true] {
                for fg in [false, true] {
                    for reflex in [false, true] {
                        let baseline = resolve_pacing_controls(
                            FramePacingMode::Default, base_adaptive, base_gate, fg, reflex, false, false,
                        );
                        let fallback = resolve_pacing_controls(
                            FramePacingMode::Adaptive, base_adaptive, base_gate, fg, reflex, true, false,
                        );
                        assert_eq!(fallback.allow_adaptive_flip, baseline.allow_adaptive_flip);
                        assert_eq!(fallback.allow_present_gate, baseline.allow_present_gate);
                        assert_eq!(fallback.swapchain_buffers_hint, baseline.swapchain_buffers_hint);
                        assert_eq!(fallback.owner, baseline.owner);
                        assert_eq!(fallback.effective, "fallback_missing_telemetry");
                        assert_eq!(
                            skip_drain_flips(FramePacingMode::Adaptive, fg, reflex, false),
                            skip_drain_flips(FramePacingMode::Default, fg, reflex, false),
                        );
                    }
                }
            }
        }

        // LowLatency disables blocking hold and present gate and hints 2 buffers.
        let ll = resolve_pacing_controls(FramePacingMode::LowLatency, true, true, false, false, false, false);
        assert_eq!((ll.allow_adaptive_flip, ll.allow_present_gate, ll.swapchain_buffers_hint), (false, false, Some(2)));
        assert_eq!(ll.effective, "low_latency_direct");

        // Adaptive falls back cleanly when telemetry is disabled.
        let fb = resolve_pacing_controls(FramePacingMode::Adaptive, true, true, false, false, true, false);
        assert_eq!((fb.allow_adaptive_flip, fb.allow_present_gate, fb.effective), (true, true, "fallback_missing_telemetry"));
        // Adaptive actively suppresses BOTH blocking hold and gate when PresentBound/GpuBound is confirmed.
        let sup = resolve_pacing_controls(FramePacingMode::Adaptive, true, true, false, false, true, true);
        assert!(!sup.allow_adaptive_flip);
        assert!(!sup.allow_present_gate);
        assert_eq!(sup.owner, LimiterOwner::AdaptiveYield);
        assert_eq!(sup.effective, "adaptive_hold_yielded");
        let base_off = resolve_pacing_controls(FramePacingMode::Adaptive, false, true, false, false, false, true);
        assert!(!base_off.allow_adaptive_flip);
        assert_eq!(base_off.effective, "adaptive_base_off");
        let ok = resolve_pacing_controls(FramePacingMode::Adaptive, true, true, false, false, false, true);
        assert!(ok.allow_adaptive_flip);
        assert_eq!(ok.owner, LimiterOwner::EngineFlipPacer);
        assert_eq!(ok.effective, "adaptive_balanced");
    }

    #[test]
    fn flow_scheduler_handles_v0113_rtx3050_profile_and_recovers() {
        let mut flow = FlowScheduler::new(4);
        assert_eq!(flow.observe_native_frame(0), None);
        // Steady v0.1.13 baseline (~17.75 FPS = 56.34 ms).
        for _ in 0..8 {
            let dl = flow.observe_native_frame(56_340).expect("valid deadline");
            assert!(dl >= 56_340.0);
        }
        assert!(!flow.spike_active());
        // Recurring dip to ~12 FPS (83.3 ms) triggers spike_active without poisoning deadline.
        let dl_after_spike = flow.observe_native_frame(83_300).unwrap();
        assert!(flow.spike_active());
        assert!(dl_after_spike < 75_000.0);
        // Recovery hysteresis requires 4 consecutive calm frames.
        for _ in 0..3 {
            flow.observe_native_frame(56_340);
            assert!(flow.spike_active());
        }
        flow.observe_native_frame(56_340);
        assert!(!flow.spike_active());
        // Device loss / mode switch resets cleanly.
        flow.reset();
        assert_eq!(flow.deadline_us(), None);
        assert!(!flow.spike_active());
    }

    #[test]
    fn dominant_spike_cause_identifies_largest_wait() {
        let none = Summary { stalls_50ms: 0, avg_gpu_wait_us: 20_000.0, ..Summary::default() };
        assert_eq!(dominant_spike_cause(&none), "none");

        let unknown = Summary { stalls_50ms: 3, ..Summary::default() };
        assert_eq!(dominant_spike_cause(&unknown), "unknown");

        let present = Summary {
            stalls_50ms: 5,
            avg_gpu_wait_us: 10_000.0,
            avg_present_us: 32_000.0,
            avg_prep_us: 5_000.0,
            ..Summary::default()
        };
        assert_eq!(dominant_spike_cause(&present), "present");

        let pso = Summary {
            stalls_50ms: 2,
            avg_pso_wait_us: 90_000.0,
            avg_present_us: 10_000.0,
            ..Summary::default()
        };
        assert_eq!(dominant_spike_cause(&pso), "pso_wait");
    }
}
