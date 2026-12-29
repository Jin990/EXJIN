//! EXJIN original feedback-driven memory budget and residency recovery policy
//! (GPL-3.0-or-later).
//!
//! Combines VRAM usage, effective budget, shared-memory spillover, heap
//! fragmentation, and system RAM headroom into a single hysteretic policy that:
//!
//! - Treats heap fragmentation (`CompactHeaps` / `TrimTempUploads`) before
//!   degrading visual quality.
//! - Protects `NearbyForeground` quality until `Emergency` OOM risk.
//! - Guards system RAM (default 4096 MiB floor) so reducing VRAM pressure does
//!   not shift runaway memory usage into system RAM or swap.
//! - Uses bounded wall-clock + frame-count recovery so low-FPS sessions do not
//!   lock distant textures blurry indefinitely while preventing thrashing.
//! - Scales purely from reported adapter budget with no universal 6 GB cap.

/// Maximum single-frame elapsed time credited to recovery (prevents alt-tab or
/// debugger pauses from dropping multiple pressure tiers at once).
pub const MAX_STEP_MS: u64 = 250;

/// Default minimum physical RAM safety floor (MiB), matching pipeline preload policy.
pub const DEFAULT_RAM_FLOOR_MB: u32 = 4_096;

/// Combined VRAM, fragmentation, and system RAM observation for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemorySample {
    pub vram_used_mb: u32,
    pub vram_effective_budget_mb: u32,
    pub vram_shared_spill_mb: u32,
    pub fg_reserve_mb: u32,
    /// Largest contiguous free block in texture/pool heaps (MiB), 0 if unknown.
    pub largest_free_block_mb: u32,
    /// Total free space across those heaps (MiB), 0 if unknown.
    pub total_free_mb: u32,
    /// Allocation failures observed since the previous tick.
    pub failed_allocs: u32,
    /// Available physical system RAM (MiB), 0 if unknown.
    pub ram_free_mb: u32,
    /// Total physical system RAM (MiB), 0 if unknown.
    pub ram_total_mb: u32,
    /// Process committed memory (MiB), 0 if unknown.
    pub commit_used_mb: u32,
    /// Wall-clock milliseconds since the previous tick.
    pub elapsed_ms: u64,
    /// Set to true to abort/skip state mutation for this tick.
    pub cancelled: bool,
}

/// Overall combined memory pressure state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PressureState {
    #[default]
    Clear,
    Warm,
    High,
    Critical,
    Emergency,
}

/// Residency priority zones ordered from highest to lowest visual importance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidencyZone {
    /// Player character, active vehicle, immediate road/props. Protected until `Emergency`.
    NearbyForeground,
    /// Mid-range buildings, vehicles, foliage. Degraded only under `High+`.
    Midground,
    /// Distant terrain, skyline, far imposters. First to shed, bounded recovery.
    DistantStreaming,
}

/// Action recommended by [`MemoryPolicyController::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryAction {
    Hold,
    /// Defragment/compact heaps before lowering any texture quality.
    CompactHeaps,
    /// Release temporary staging/upload buffers while VRAM is below hard exhaustion.
    TrimTempUploads,
    /// Pause speculative shader/pipeline preloads to protect physical RAM.
    PausePreloads,
    /// Limit per-frame streaming upgrades during warm/high pressure.
    ThrottleStreaming { max_upgrades_per_frame: u32 },
    /// Raise the mip-drop level (0 = full, 1..=3 = coarser) for a specific zone.
    DegradeZone { zone: ResidencyZone, target_drop: u8 },
    /// Recover one mip-drop level toward full quality for a specific zone.
    RecoverZone { zone: ResidencyZone, new_drop: u8 },
}

/// Tunable thresholds for [`MemoryPolicyController`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryConfig {
    pub ram_floor_mb: u32,
    /// Shared-memory spillover ratio of effective budget triggering `High`.
    pub shared_spill_warn_mb: u32,
    /// VRAM utilization thresholds as percentages of effective budget.
    pub warm_pct: u8,
    pub high_pct: u8,
    pub critical_pct: u8,
    pub emergency_pct: u8,
    /// Hysteresis margin subtracted before treating VRAM as calm enough to recover.
    pub recover_margin_pct: u8,
    /// Fragmentation ratio threshold (`largest_free / total_free <= pct`).
    pub frag_ratio_pct: u8,
    /// Consecutive hot frames before raising pressure state.
    pub raise_frames: u32,
    /// Minimum calm frames before recovering a degraded zone.
    pub min_calm_frames: u32,
    /// Base calm wall-clock requirement before recovery (scales with bounces, capped).
    pub base_recovery_ms: u64,
    /// Hard upper bound on calm wall-clock recovery so low FPS does not stick blurry.
    pub max_recovery_ms: u64,
    /// Maximum bounce backoff exponent (`base << bounces.min(max_bounces)`).
    pub max_bounces: u32,
    /// Maximum frames after a recovery during which a re-raise counts as a bounce.
    pub bounce_window_frames: u32,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            ram_floor_mb: DEFAULT_RAM_FLOOR_MB,
            shared_spill_warn_mb: 768,
            warm_pct: 80,
            high_pct: 90,
            critical_pct: 96,
            emergency_pct: 100,
            recover_margin_pct: 6,
            frag_ratio_pct: 25,
            raise_frames: 8,
            min_calm_frames: 45,
            base_recovery_ms: 4_000,
            max_recovery_ms: 15_000,
            max_bounces: 3,
            bounce_window_frames: 300,
        }
    }
}

/// Current per-zone mip-drop state (0 = full, higher = coarser).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZoneDrops {
    pub nearby: u8,
    pub midground: u8,
    pub distant: u8,
}

/// Hysteretic memory-budget and residency recovery state machine.
pub struct MemoryPolicyController {
    cfg: MemoryConfig,
    state: PressureState,
    zones: ZoneDrops,
    hot_frames: u32,
    calm_frames: u32,
    calm_ms: u64,
    bounces: u32,
    frames_since_recovery: u32,
    preloads_paused: bool,
    raises: u64,
    recoveries: u64,
    compactions: u64,
}

impl MemoryPolicyController {
    pub fn new(cfg: MemoryConfig) -> Self {
        Self {
            cfg,
            state: PressureState::Clear,
            zones: ZoneDrops::default(),
            hot_frames: 0,
            calm_frames: 0,
            calm_ms: 0,
            bounces: 0,
            frames_since_recovery: u32::MAX,
            preloads_paused: false,
            raises: 0,
            recoveries: 0,
            compactions: 0,
        }
    }

    pub fn state(&self) -> PressureState {
        self.state
    }

    pub fn zones(&self) -> ZoneDrops {
        self.zones
    }

    pub fn preloads_paused(&self) -> bool {
        self.preloads_paused
    }

    pub fn bounces(&self) -> u32 {
        self.bounces
    }

    pub fn raises(&self) -> u64 {
        self.raises
    }

    pub fn recoveries(&self) -> u64 {
        self.recoveries
    }

    pub fn compactions(&self) -> u64 {
        self.compactions
    }

    fn effective_budget_mb(sample: &MemorySample) -> u32 {
        sample
            .vram_effective_budget_mb
            .saturating_sub(sample.fg_reserve_mb)
    }

    fn usage_pct(used_mb: u32, budget_mb: u32) -> u8 {
        if budget_mb == 0 {
            return 0;
        }
        ((u64::from(used_mb) * 100) / u64::from(budget_mb)).min(255) as u8
    }

    fn is_fragmented(&self, sample: &MemorySample) -> bool {
        if sample.total_free_mb == 0 || sample.largest_free_block_mb == 0 {
            return false;
        }
        let ratio_pct = (u64::from(sample.largest_free_block_mb) * 100)
            / u64::from(sample.total_free_mb);
        ratio_pct <= u64::from(self.cfg.frag_ratio_pct)
    }

    fn ram_low(&self, sample: &MemorySample) -> bool {
        sample.ram_free_mb != 0 && sample.ram_free_mb < self.cfg.ram_floor_mb
    }

    fn target_state(&self, sample: &MemorySample, pct: u8) -> PressureState {
        let spill_high = sample.vram_shared_spill_mb >= self.cfg.shared_spill_warn_mb;
        if pct >= self.cfg.emergency_pct || (sample.failed_allocs > 0 && !self.is_fragmented(sample)) {
            PressureState::Emergency
        } else if pct >= self.cfg.critical_pct {
            PressureState::Critical
        } else if pct >= self.cfg.high_pct || spill_high {
            PressureState::High
        } else if pct >= self.cfg.warm_pct {
            PressureState::Warm
        } else {
            PressureState::Clear
        }
    }

    fn recovery_required_ms(&self) -> u64 {
        let shift = self.bounces.min(self.cfg.max_bounces).min(16);
        self.cfg
            .base_recovery_ms
            .saturating_mul(1u64 << shift)
            .min(self.cfg.max_recovery_ms)
    }

    /// Advances the policy by one frame sample. Safe on cancelled or zero-budget inputs.
    pub fn step(&mut self, sample: MemorySample) -> MemoryAction {
        if sample.cancelled {
            return MemoryAction::Hold;
        }
        self.frames_since_recovery = self.frames_since_recovery.saturating_add(1);

        let ram_low = self.ram_low(&sample);
        if ram_low {
            if !self.preloads_paused {
                self.preloads_paused = true;
                self.calm_frames = 0;
                self.calm_ms = 0;
                return MemoryAction::PausePreloads;
            }
        } else if sample.ram_free_mb >= self.cfg.ram_floor_mb.saturating_add(512) {
            self.preloads_paused = false;
        }

        let budget = Self::effective_budget_mb(&sample);
        if budget == 0 {
            return MemoryAction::Hold;
        }

        let pct = Self::usage_pct(sample.vram_used_mb, budget);
        let fragmented = self.is_fragmented(&sample);

        // Prefer compaction / temp trimming over degrading visual quality when
        // allocation failures stem from fragmentation rather than exhaustion.
        if sample.failed_allocs > 0 && fragmented && pct < self.cfg.critical_pct {
            self.compactions = self.compactions.saturating_add(1);
            return MemoryAction::CompactHeaps;
        }
        if fragmented && pct >= self.cfg.warm_pct && pct < self.cfg.high_pct {
            self.compactions = self.compactions.saturating_add(1);
            return MemoryAction::TrimTempUploads;
        }

        let desired = self.target_state(&sample, pct);
        let re_spike = desired == self.state
            && desired >= PressureState::High
            && (desired == PressureState::Emergency
                || (self.state == PressureState::High && self.zones.distant == 0)
                || (self.state == PressureState::Critical && (self.zones.distant < 3 || self.zones.midground == 0)));
        if desired > self.state || re_spike {
            self.calm_frames = 0;
            self.calm_ms = 0;
            self.hot_frames = self.hot_frames.saturating_add(1);
            let immediate = desired == PressureState::Emergency;
            if immediate || self.hot_frames >= self.cfg.raise_frames.max(1) {
                self.hot_frames = 0;
                if self.frames_since_recovery <= self.cfg.bounce_window_frames {
                    self.bounces = self.bounces.saturating_add(1).min(self.cfg.max_bounces);
                }
                if desired > self.state {
                    self.raises = self.raises.saturating_add(1);
                }
                self.state = desired;
                return self.apply_degrade_for_state(desired);
            }
            return MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 4 };
        }

        self.hot_frames = 0;
        if ram_low {
            // Do not recover quality into higher allocations while RAM is below floor.
            self.calm_frames = 0;
            self.calm_ms = 0;
            return MemoryAction::Hold;
        }

        let calm_ceiling = self.cfg.warm_pct.saturating_sub(self.cfg.recover_margin_pct);
        let truly_calm = pct <= calm_ceiling && sample.vram_shared_spill_mb < self.cfg.shared_spill_warn_mb / 2;
        if !truly_calm {
            self.calm_frames = 0;
            self.calm_ms = 0;
            return if self.state >= PressureState::High {
                MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 4 }
            } else {
                MemoryAction::Hold
            };
        }

        self.calm_frames = self.calm_frames.saturating_add(1);
        self.calm_ms = self.calm_ms.saturating_add(sample.elapsed_ms.min(MAX_STEP_MS));
        let needed_ms = self.recovery_required_ms();
        if self.calm_frames >= self.cfg.min_calm_frames && self.calm_ms >= needed_ms {
            self.calm_frames = 0;
            self.calm_ms = 0;
            self.frames_since_recovery = 0;
            self.recoveries = self.recoveries.saturating_add(1);
            if let Some(action) = self.recover_one_zone() {
                return action;
            }
            if self.state > PressureState::Clear {
                self.state = match self.state {
                    PressureState::Emergency => PressureState::Critical,
                    PressureState::Critical => PressureState::High,
                    PressureState::High => PressureState::Warm,
                    PressureState::Warm | PressureState::Clear => PressureState::Clear,
                };
            }
        }
        MemoryAction::Hold
    }

    fn apply_degrade_for_state(&mut self, state: PressureState) -> MemoryAction {
        match state {
            PressureState::Clear => MemoryAction::Hold,
            PressureState::Warm => MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 8 },
            PressureState::High => {
                if self.zones.distant < 2 {
                    self.zones.distant += 1;
                    MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: self.zones.distant }
                } else {
                    MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 4 }
                }
            }
            PressureState::Critical => {
                if self.zones.distant < 3 {
                    self.zones.distant = 3;
                    MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 3 }
                } else if self.zones.midground < 1 {
                    self.zones.midground = 1;
                    MemoryAction::DegradeZone { zone: ResidencyZone::Midground, target_drop: 1 }
                } else {
                    MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 1 }
                }
            }
            PressureState::Emergency => {
                if self.zones.distant < 3 {
                    self.zones.distant = 3;
                    MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 3 }
                } else if self.zones.midground < 2 {
                    self.zones.midground = 2;
                    MemoryAction::DegradeZone { zone: ResidencyZone::Midground, target_drop: 2 }
                } else if self.zones.nearby < 1 {
                    self.zones.nearby = 1;
                    MemoryAction::DegradeZone { zone: ResidencyZone::NearbyForeground, target_drop: 1 }
                } else {
                    MemoryAction::TrimTempUploads
                }
            }
        }
    }

    /// Recovers highest-priority degraded zone first so nearby visual quality
    /// returns before midground, and midground before distant streaming.
    fn recover_one_zone(&mut self) -> Option<MemoryAction> {
        if self.zones.nearby > 0 {
            self.zones.nearby -= 1;
            return Some(MemoryAction::RecoverZone {
                zone: ResidencyZone::NearbyForeground,
                new_drop: self.zones.nearby,
            });
        }
        if self.zones.midground > 0 {
            self.zones.midground -= 1;
            return Some(MemoryAction::RecoverZone {
                zone: ResidencyZone::Midground,
                new_drop: self.zones.midground,
            });
        }
        if self.zones.distant > 0 {
            self.zones.distant -= 1;
            return Some(MemoryAction::RecoverZone {
                zone: ResidencyZone::DistantStreaming,
                new_drop: self.zones.distant,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rtx_3050_sample(used_mb: u32, elapsed_ms: u64) -> MemorySample {
        MemorySample {
            vram_used_mb: used_mb,
            vram_effective_budget_mb: 5_233,
            fg_reserve_mb: 283,
            ram_free_mb: 6_500,
            ram_total_mb: 16_384,
            elapsed_ms,
            ..MemorySample::default()
        }
    }

    #[test]
    fn high_end_gpu_remains_clear_with_no_6gb_cap() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let sample = MemorySample {
            vram_used_mb: 7_200,
            vram_effective_budget_mb: 11_800,
            ram_free_mb: 18_000,
            ram_total_mb: 32_768,
            elapsed_ms: 16,
            ..MemorySample::default()
        };
        for _ in 0..100 {
            assert_eq!(ctrl.step(sample), MemoryAction::Hold);
        }
        assert_eq!(ctrl.state(), PressureState::Clear);
        assert_eq!(ctrl.zones(), ZoneDrops::default());
    }

    #[test]
    fn fragmentation_triggers_compaction_before_degrading_textures() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let fragmented = MemorySample {
            vram_used_mb: 3_800,
            vram_effective_budget_mb: 5_233,
            largest_free_block_mb: 64,
            total_free_mb: 1_433,
            failed_allocs: 2,
            ram_free_mb: 6_500,
            elapsed_ms: 33,
            ..MemorySample::default()
        };
        assert_eq!(ctrl.step(fragmented), MemoryAction::CompactHeaps);
        assert_eq!(ctrl.zones(), ZoneDrops::default());
        assert_eq!(ctrl.compactions(), 1);
    }

    #[test]
    fn nearby_foreground_is_protected_until_emergency_and_recovers_first() {
        let cfg = MemoryConfig { raise_frames: 2, ..MemoryConfig::default() };
        let mut ctrl = MemoryPolicyController::new(cfg);

        // High pressure (v0.1.9 diagnostic: ~4.95 GB used vs ~4.95 GB effective after reserve).
        for _ in 0..2 {
            let _ = ctrl.step(rtx_3050_sample(4_650, 50));
        }
        assert_eq!(ctrl.zones().nearby, 0);
        assert_eq!(ctrl.zones().midground, 0);
        assert_eq!(ctrl.zones().distant, 1);

        // Emergency immediately hits distant -> midground -> nearby.
        assert_eq!(
            ctrl.step(rtx_3050_sample(5_100, 50)),
            MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 3 }
        );
        assert_eq!(
            ctrl.step(rtx_3050_sample(5_100, 50)),
            MemoryAction::DegradeZone { zone: ResidencyZone::Midground, target_drop: 2 }
        );
        assert_eq!(
            ctrl.step(rtx_3050_sample(5_100, 50)),
            MemoryAction::DegradeZone { zone: ResidencyZone::NearbyForeground, target_drop: 1 }
        );

        // Calm recovery restores nearby first, even with alt-tab pauses clamped.
        let mut recovered = None;
        for _ in 0..100 {
            let act = ctrl.step(rtx_3050_sample(2_800, 60_000));
            if matches!(act, MemoryAction::RecoverZone { .. }) {
                recovered = Some(act);
                break;
            }
        }
        assert_eq!(
            recovered,
            Some(MemoryAction::RecoverZone { zone: ResidencyZone::NearbyForeground, new_drop: 0 })
        );
        assert!(ctrl.recoveries() == 1);
    }

    #[test]
    fn ram_floor_pauses_preloads_and_blocks_quality_recovery() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let low_ram = MemorySample { ram_free_mb: 3_881, ..rtx_3050_sample(2_500, 100) };
        assert_eq!(ctrl.step(low_ram), MemoryAction::PausePreloads);
        assert!(ctrl.preloads_paused());

        // Subsequent calm VRAM ticks still hold while RAM stays below 4096 MiB floor.
        for _ in 0..100 {
            assert_eq!(ctrl.step(low_ram), MemoryAction::Hold);
        }
        assert_eq!(ctrl.recoveries(), 0);

        // Once RAM headroom returns past hysteresis margin, preloads resume.
        let ok_ram = MemorySample { ram_free_mb: 5_000, ..rtx_3050_sample(2_500, 100) };
        let _ = ctrl.step(ok_ram);
        assert!(!ctrl.preloads_paused());
    }

    #[test]
    fn shared_spill_and_bounce_backoff_prevent_thrashing_and_cancel_is_safe() {
        let cfg = MemoryConfig { raise_frames: 1, min_calm_frames: 10, base_recovery_ms: 1_000, max_recovery_ms: 4_000, ..MemoryConfig::default() };
        let mut ctrl = MemoryPolicyController::new(cfg);
        let spill = MemorySample { vram_shared_spill_mb: 1_000, ..rtx_3050_sample(3_000, 100) };
        assert!(matches!(ctrl.step(spill), MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 1 }));

        // Cancelled tick changes nothing.
        let cancelled = MemorySample { cancelled: true, ..spill };
        assert_eq!(ctrl.step(cancelled), MemoryAction::Hold);

        // Zero budget is handled safely without panics.
        let zero = MemorySample { vram_effective_budget_mb: 0, fg_reserve_mb: 0, ..MemorySample::default() };
        assert_eq!(ctrl.step(zero), MemoryAction::Hold);

        // Recover once, then re-raise inside bounce window -> bounce increments.
        let mut recovered = false;
        for _ in 0..20 {
            if matches!(ctrl.step(rtx_3050_sample(2_000, 100)), MemoryAction::RecoverZone { .. }) {
                recovered = true;
                break;
            }
        }
        assert!(recovered);
        assert!(matches!(ctrl.step(spill), MemoryAction::DegradeZone { .. }));
        assert_eq!(ctrl.bounces(), 1);
        assert_eq!(ctrl.recovery_required_ms(), 2_000);
    }
}
