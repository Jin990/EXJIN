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
}
