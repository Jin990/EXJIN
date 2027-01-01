//! EXJIN Memory — original feedback-driven VRAM, system RAM, and commit
//! residency recovery controller (GPL-3.0-or-later).
//!
//! Combines VRAM usage, effective budget, shared-memory spillover, heap
//! fragmentation, physical RAM headroom, **and system commit headroom** into a
//! single hysteretic policy:
//!
//! - Unavailable RAM/commit counters are represented as `None` (unknown),
//!   **never** as `0`.
//! - Reclaims completed temporary uploads, unused allocations, and empty heaps
//!   respecting GPU fence completion before degrading texture quality.
//! - Treats heap fragmentation (`CompactHeaps` / `TrimTempUploads`) before
//!   degrading any zone.
//! - Protects `NearbyForeground` quality until `Emergency` OOM risk.
//! - Guards system RAM (default 4096 MiB floor) and commit (default 3072 MiB
//!   floor) so relieving VRAM pressure never shifts runaway usage into RAM/swap.
//! - Uses bounded wall-clock + frame-count recovery so low-FPS sessions do not
//!   lock distant textures blurry indefinitely while preventing thrashing.
//! - Scales purely from reported adapter budget with no universal 5/6 GB cap.

/// Maximum single-frame elapsed time credited to recovery (prevents alt-tab or
/// debugger pauses from dropping multiple pressure tiers at once).
pub const MAX_STEP_MS: u64 = 250;

/// Default minimum physical RAM safety floor (MiB), matching pipeline preload policy.
pub const DEFAULT_RAM_FLOOR_MB: u32 = 4_096;

/// Default minimum available system commit floor (MiB).
pub const DEFAULT_COMMIT_FLOOR_MB: u32 = 3_072;

/// Combined VRAM, fragmentation, fence-reclaimable, and system RAM/commit sample.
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
    /// Completed temporary upload bytes past the GPU fence (MiB).
    pub reclaimable_temp_mb: u32,
    /// Completely empty heaps whose GPU fences have cleared (count).
    pub empty_heaps_ready: u32,
    /// Allocation failures observed since the previous tick.
    pub failed_allocs: u32,
    /// Available physical system RAM (MiB), `None` when query is unavailable.
    pub ram_free_mb: Option<u32>,
    /// Total physical system RAM (MiB), `None` when query is unavailable.
    pub ram_total_mb: Option<u32>,
    /// Available system commit charge (MiB), `None` when query is unavailable.
    pub commit_free_mb: Option<u32>,
    /// Process committed private memory (MiB), `None` when query is unavailable.
    pub commit_used_mb: Option<u32>,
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
    /// Release fence-completed temporary upload/staging buffers first.
    ReclaimCompletedUploads,
    /// Release completely empty heaps whose GPU fences have signaled.
    ReleaseEmptyHeaps,
    /// Defragment/compact heaps before lowering any texture quality.
    CompactHeaps,
    /// Release temporary staging/upload buffers while VRAM is below hard exhaustion.
    TrimTempUploads,
    /// Pause speculative shader/pipeline preloads to protect physical RAM/commit.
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
    pub commit_floor_mb: u32,
    /// Shared-memory spillover threshold as % of effective VRAM budget (min 512 MiB).
    pub shared_spill_warn_pct: u8,
    /// VRAM utilization thresholds as percentages of effective budget.
    pub warm_pct: u8,
    pub high_pct: u8,
    pub critical_pct: u8,
    pub emergency_pct: u8,
    /// Hysteresis margin subtracted before treating VRAM as calm enough to recover.
    pub recover_margin_pct: u8,
    /// Fragmentation ratio threshold (`largest_free / total_free <= pct`).
    pub frag_ratio_pct: u8,
    /// Minimum reclaimable temp upload MiB before issuing `ReclaimCompletedUploads`.
    pub reclaim_temp_threshold_mb: u32,
    /// Consecutive hot frames before raising pressure state.
    pub raise_frames: u32,
    /// Minimum frames between consecutive compaction/trim requests.
    pub compaction_cooldown_frames: u32,
    /// Minimum frames between consecutive quality recoveries (paced recovery).
    pub min_frames_between_recoveries: u32,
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
            commit_floor_mb: DEFAULT_COMMIT_FLOOR_MB,
            shared_spill_warn_pct: 15,
            warm_pct: 80,
            high_pct: 90,
            critical_pct: 96,
            emergency_pct: 100,
            recover_margin_pct: 6,
            frag_ratio_pct: 25,
            reclaim_temp_threshold_mb: 64,
            raise_frames: 8,
            compaction_cooldown_frames: 60,
            min_frames_between_recoveries: 60,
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

/// Fence-aware lifetime guard ensuring a pooled/temporary resource is never
/// reclaimed while the GPU queue may still read or write it.
pub fn can_reclaim_after_fence(resource_fence: u64, completed_fence: u64, active_refs: u32) -> bool {
    active_refs == 0 && completed_fence >= resource_fence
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
    frames_since_compaction: u32,
    preloads_paused: bool,
    raises: u64,
    recoveries: u64,
    compactions: u64,
    reclaims: u64,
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
            frames_since_compaction: u32::MAX,
            preloads_paused: false,
            raises: 0,
            recoveries: 0,
            compactions: 0,
            reclaims: 0,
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

    pub fn reclaims(&self) -> u64 {
        self.reclaims
    }

    fn effective_budget_mb(sample: &MemorySample) -> u32 {
        sample
            .vram_effective_budget_mb
            .saturating_sub(sample.fg_reserve_mb)
    }

    fn shared_spill_warn_mb(&self, effective_budget_mb: u32) -> u32 {
        let scaled = (u64::from(effective_budget_mb) * u64::from(self.cfg.shared_spill_warn_pct)) / 100;
        scaled.max(512).min(u64::from(u32::MAX)) as u32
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

    fn host_memory_low(&self, sample: &MemorySample) -> bool {
        let ram_low = sample.ram_free_mb.is_some_and(|free| free < self.cfg.ram_floor_mb);
        let commit_low = sample.commit_free_mb.is_some_and(|free| free < self.cfg.commit_floor_mb);
        ram_low || commit_low
    }

    fn host_memory_recovered(&self, sample: &MemorySample) -> bool {
        let ram_ok = sample
            .ram_free_mb
            .is_none_or(|free| free >= self.cfg.ram_floor_mb.saturating_add(512));
        let commit_ok = sample
            .commit_free_mb
            .is_none_or(|free| free >= self.cfg.commit_floor_mb.saturating_add(512));
        ram_ok && commit_ok
    }

    fn target_state(&self, sample: &MemorySample, pct: u8, spill_warn_mb: u32) -> PressureState {
        let spill_high = sample.vram_shared_spill_mb >= spill_warn_mb;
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

    /// Quality-preserving governor wrapper: delegates to [`Self::step`] but converts
    /// any automatic `DegradeZone` action into bounded streaming throttling unless
    /// the caller explicitly opted into lower-quality profiles (`allow_quality_degrade`).
    /// Never modifies resources still owned by an active GPU fence.
    pub fn step_governor(
        &mut self,
        sample: MemorySample,
        allow_quality_degrade: bool,
    ) -> MemoryAction {
        let action = self.step(sample);
        if !allow_quality_degrade && matches!(action, MemoryAction::DegradeZone { .. }) {
            self.zones = ZoneDrops::default();
            // Do not aggressively choke streaming upgrades on mild/high pressure;
            // only apply a gentle cap on Critical/Emergency to protect distant roads/buildings.
            if self.state >= PressureState::Critical {
                return MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 4 };
            }
            return MemoryAction::Hold;
        }
        action
    }

    /// Optional-VRAM governor entry point ensuring unknown DXGI `LOCAL`/`NON_LOCAL`
    /// measurements (`None`) are **never** fabricated as `0`. When VRAM usage or
    /// budget is unknown, only host RAM/commit safety (`PausePreloads` / reclamation)
    /// is evaluated — VRAM `PressureState` and calm recovery timers stay untouched.
    pub fn step_with_optional_vram(
        &mut self,
        vram_used_mb: Option<u32>,
        vram_budget_mb: Option<u32>,
        shared_used_mb: Option<u32>,
        base: MemorySample,
        allow_quality_degrade: bool,
    ) -> MemoryAction {
        // Drivers can report a transient zero budget. Treat it as unavailable
        // so host RAM pressure protection still runs independently.
        let (Some(used), Some(budget)) = (vram_used_mb, vram_budget_mb.filter(|b| *b > 0)) else {
            if base.cancelled {
                return MemoryAction::Hold;
            }
            let host_low = self.host_memory_low(&base);
            if host_low {
                if !self.preloads_paused {
                    self.preloads_paused = true;
                    self.calm_frames = 0;
                    self.calm_ms = 0;
                    return MemoryAction::PausePreloads;
                }
                if base.reclaimable_temp_mb >= self.cfg.reclaim_temp_threshold_mb {
                    self.reclaims = self.reclaims.saturating_add(1);
                    return MemoryAction::ReclaimCompletedUploads;
                }
                if base.empty_heaps_ready > 0 {
                    self.reclaims = self.reclaims.saturating_add(1);
                    return MemoryAction::ReleaseEmptyHeaps;
                }
            } else if self.host_memory_recovered(&base) {
                self.preloads_paused = false;
            }
            return MemoryAction::Hold;
        };
        let sample = MemorySample {
            vram_used_mb: used,
            vram_effective_budget_mb: budget,
            vram_shared_spill_mb: shared_used_mb.unwrap_or(0),
            ..base
        };
        self.step_governor(sample, allow_quality_degrade)
    }

    /// Advances the policy by one frame sample. Safe on cancelled, unknown-RAM, or zero-budget inputs.
    pub fn step(&mut self, sample: MemorySample) -> MemoryAction {
        if sample.cancelled {
            return MemoryAction::Hold;
        }
        self.frames_since_recovery = self.frames_since_recovery.saturating_add(1);
        self.frames_since_compaction = self.frames_since_compaction.saturating_add(1);

        let host_low = self.host_memory_low(&sample);
        if host_low {
            if !self.preloads_paused {
                self.preloads_paused = true;
                self.calm_frames = 0;
                self.calm_ms = 0;
                return MemoryAction::PausePreloads;
            }
        } else if self.host_memory_recovered(&sample) {
            self.preloads_paused = false;
        }

        let budget = Self::effective_budget_mb(&sample);
        if budget == 0 {
            return MemoryAction::Hold;
        }

        let pct = Self::usage_pct(sample.vram_used_mb, budget);
        let fragmented = self.is_fragmented(&sample);
        let spill_warn_mb = self.shared_spill_warn_mb(budget);

        // Safe reclamation ordering before any visual quality loss:
        // 1. Fence-completed temporary upload buffers.
        // 2. Empty heaps whose GPU fences have cleared.
        // 3. Compaction when fragmentation causes allocation failure (rate-limited).
        if (host_low || pct >= self.cfg.warm_pct)
            && sample.reclaimable_temp_mb >= self.cfg.reclaim_temp_threshold_mb
        {
            self.reclaims = self.reclaims.saturating_add(1);
            return MemoryAction::ReclaimCompletedUploads;
        }
        if (host_low || pct >= self.cfg.warm_pct) && sample.empty_heaps_ready > 0 {
            self.reclaims = self.reclaims.saturating_add(1);
            return MemoryAction::ReleaseEmptyHeaps;
        }
        let can_compact = self.frames_since_compaction >= self.cfg.compaction_cooldown_frames;
        if sample.failed_allocs > 0 && fragmented && pct < self.cfg.critical_pct && can_compact {
            self.compactions = self.compactions.saturating_add(1);
            self.frames_since_compaction = 0;
            return MemoryAction::CompactHeaps;
        }
        if fragmented && pct >= self.cfg.warm_pct && pct < self.cfg.high_pct && can_compact {
            self.compactions = self.compactions.saturating_add(1);
            self.frames_since_compaction = 0;
            return MemoryAction::TrimTempUploads;
        }

        let desired = self.target_state(&sample, pct, spill_warn_mb);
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
        if host_low {
            self.calm_frames = 0;
            self.calm_ms = 0;
            return MemoryAction::Hold;
        }

        let calm_ceiling = self.cfg.warm_pct.saturating_sub(self.cfg.recover_margin_pct);
        let truly_calm = pct <= calm_ceiling && sample.vram_shared_spill_mb < spill_warn_mb / 2;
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
        let paced_ok = self.frames_since_recovery >= self.cfg.min_frames_between_recoveries;
        if self.calm_frames >= self.cfg.min_calm_frames && self.calm_ms >= needed_ms && paced_ok {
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
            ram_free_mb: Some(6_500),
            ram_total_mb: Some(16_384),
            commit_free_mb: Some(8_000),
            elapsed_ms,
            ..MemorySample::default()
        }
    }

    #[test]
    fn zero_adapter_budget_still_protects_host_ram() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let low = MemorySample {
            ram_free_mb: Some(512),
            commit_free_mb: Some(768),
            reclaimable_temp_mb: 128,
            elapsed_ms: 250,
            ..MemorySample::default()
        };
        assert_eq!(
            ctrl.step_with_optional_vram(Some(123), Some(0), None, low, false),
            MemoryAction::PausePreloads
        );
        assert!(ctrl.preloads_paused());
        assert_eq!(
            ctrl.step_with_optional_vram(Some(123), Some(0), None, low, false),
            MemoryAction::ReclaimCompletedUploads
        );
        assert_eq!(ctrl.state(), PressureState::Clear);
    }

    #[test]
    fn unknown_ram_and_commit_are_never_treated_as_zero() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let unknown = MemorySample {
            ram_free_mb: None,
            commit_free_mb: None,
            ..rtx_3050_sample(2_000, 16)
        };
        assert_eq!(ctrl.step(unknown), MemoryAction::Hold);
        assert!(!ctrl.preloads_paused());
    }

    #[test]
    fn reclaims_temp_uploads_and_empty_heaps_before_degrading_quality() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        assert!(!can_reclaim_after_fence(10, 9, 0));
        assert!(!can_reclaim_after_fence(10, 10, 1));
        assert!(can_reclaim_after_fence(10, 10, 0));

        let with_temp = MemorySample { reclaimable_temp_mb: 128, ..rtx_3050_sample(4_500, 16) };
        assert_eq!(ctrl.step(with_temp), MemoryAction::ReclaimCompletedUploads);
        assert_eq!(ctrl.zones(), ZoneDrops::default());

        let with_empty = MemorySample { empty_heaps_ready: 2, ..rtx_3050_sample(4_500, 16) };
        assert_eq!(ctrl.step(with_empty), MemoryAction::ReleaseEmptyHeaps);
        assert_eq!(ctrl.zones(), ZoneDrops::default());
        assert_eq!(ctrl.reclaims(), 2);
    }

    #[test]
    fn commit_pressure_pauses_preloads_even_when_physical_ram_is_ample() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let low_commit = MemorySample {
            ram_free_mb: Some(6_500),
            commit_free_mb: Some(2_000),
            ..rtx_3050_sample(2_500, 100)
        };
        assert_eq!(ctrl.step(low_commit), MemoryAction::PausePreloads);
        assert!(ctrl.preloads_paused());
    }

    #[test]
    fn high_end_gpu_remains_clear_with_no_6gb_cap() {
        let mut ctrl = MemoryPolicyController::new(MemoryConfig::default());
        let sample = MemorySample {
            vram_used_mb: 7_200,
            vram_effective_budget_mb: 11_800,
            ram_free_mb: Some(18_000),
            ram_total_mb: Some(32_768),
            commit_free_mb: Some(20_000),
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
            ram_free_mb: Some(6_500),
            commit_free_mb: Some(8_000),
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

        for _ in 0..2 {
            let _ = ctrl.step(rtx_3050_sample(4_650, 50));
        }
        assert_eq!(ctrl.zones().nearby, 0);
        assert_eq!(ctrl.zones().midground, 0);
        assert_eq!(ctrl.zones().distant, 1);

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
        assert_eq!(ctrl.recoveries(), 1);
    }

    #[test]
    fn shared_spill_and_bounce_backoff_prevent_thrashing_and_cancel_is_safe() {
        let cfg = MemoryConfig { raise_frames: 1, min_calm_frames: 10, base_recovery_ms: 1_000, max_recovery_ms: 4_000, ..MemoryConfig::default() };
        let mut ctrl = MemoryPolicyController::new(cfg);
        let spill = MemorySample { vram_shared_spill_mb: 1_000, ..rtx_3050_sample(3_000, 100) };
        assert!(matches!(ctrl.step(spill), MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 1 }));

        assert_eq!(ctrl.step(MemorySample { cancelled: true, ..spill }), MemoryAction::Hold);
        assert_eq!(ctrl.step(MemorySample::default()), MemoryAction::Hold);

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

    #[test]
    fn shared_spill_threshold_scales_with_budget_and_enforces_floor() {
        let ctrl = MemoryPolicyController::new(MemoryConfig::default());
        assert_eq!(ctrl.shared_spill_warn_mb(2_048), 512);
        assert_eq!(ctrl.shared_spill_warn_mb(4_950), 742);
        assert_eq!(ctrl.shared_spill_warn_mb(11_800), 1_770);
        assert_eq!(ctrl.shared_spill_warn_mb(23_000), 3_450);
    }

    #[test]
    fn compaction_cooldown_prevents_back_to_back_compaction_requests() {
        let cfg = MemoryConfig { compaction_cooldown_frames: 4, ..MemoryConfig::default() };
        let mut ctrl = MemoryPolicyController::new(cfg);
        let fragmented = MemorySample {
            vram_used_mb: 3_800,
            vram_effective_budget_mb: 5_233,
            largest_free_block_mb: 64,
            total_free_mb: 1_433,
            failed_allocs: 1,
            ram_free_mb: Some(6_500),
            commit_free_mb: Some(8_000),
            elapsed_ms: 16,
            ..MemorySample::default()
        };
        assert_eq!(ctrl.step(fragmented), MemoryAction::CompactHeaps);
        for _ in 0..3 {
            assert_ne!(ctrl.step(fragmented), MemoryAction::CompactHeaps);
        }
        assert_eq!(ctrl.step(fragmented), MemoryAction::CompactHeaps);
        assert_eq!(ctrl.compactions(), 2);
    }

    #[test]
    fn paced_recovery_enforces_min_frames_between_consecutive_recoveries() {
        let cfg = MemoryConfig {
            raise_frames: 1,
            min_calm_frames: 2,
            min_frames_between_recoveries: 10,
            base_recovery_ms: 100,
            max_recovery_ms: 1_000,
            ..MemoryConfig::default()
        };
        let mut ctrl = MemoryPolicyController::new(cfg);
        assert_eq!(
            ctrl.step(rtx_3050_sample(5_100, 50)),
            MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 3 }
        );
        assert_eq!(
            ctrl.step(rtx_3050_sample(5_100, 50)),
            MemoryAction::DegradeZone { zone: ResidencyZone::Midground, target_drop: 2 }
        );

        let calm = rtx_3050_sample(2_500, 100);
        // First recovery fires after 2 calm frames (frames_since_recovery starts at u32::MAX).
        assert_eq!(ctrl.step(calm), MemoryAction::Hold);
        assert_eq!(
            ctrl.step(calm),
            MemoryAction::RecoverZone { zone: ResidencyZone::Midground, new_drop: 1 }
        );
        // Next 9 calm frames are held even though calm time and calm frame count are satisfied.
        for _ in 0..9 {
            assert_eq!(ctrl.step(calm), MemoryAction::Hold);
        }
        assert_eq!(
            ctrl.step(calm),
            MemoryAction::RecoverZone { zone: ResidencyZone::Midground, new_drop: 0 }
        );
        assert_eq!(ctrl.recoveries(), 2);
    }

    #[test]
    fn v0111_fg_on_vs_off_6gb_headroom_and_no_room_recovery() {
        let cfg = MemoryConfig { raise_frames: 2, compaction_cooldown_frames: 2, ..MemoryConfig::default() };
        let mut ctrl = MemoryPolicyController::new(cfg);

        // FG-on diagnostic profile: 4930 MiB used vs 5233 MiB budget with 283 MiB reserve.
        let fg_on = MemorySample {
            vram_used_mb: 4_930,
            vram_effective_budget_mb: 5_233,
            fg_reserve_mb: 283,
            largest_free_block_mb: 32,
            total_free_mb: 300,
            failed_allocs: 1,
            ram_free_mb: Some(5_500),
            commit_free_mb: Some(7_000),
            elapsed_ms: 55,
            ..MemorySample::default()
        };
        assert_eq!(ctrl.step(fg_on), MemoryAction::ThrottleStreaming { max_upgrades_per_frame: 4 });
        assert_eq!(ctrl.step(fg_on), MemoryAction::DegradeZone { zone: ResidencyZone::DistantStreaming, target_drop: 3 });

        // FG-off diagnostic profile: 4622 MiB used vs 5233 MiB budget with 0 reserve and 0 failed allocs.
        let fg_off = MemorySample {
            vram_used_mb: 4_622,
            vram_effective_budget_mb: 5_233,
            fg_reserve_mb: 0,
            failed_allocs: 0,
            ram_free_mb: Some(5_500),
            commit_free_mb: Some(7_000),
            elapsed_ms: 55,
            ..MemorySample::default()
        };
        assert_eq!(ctrl.zones().nearby, 0);
        // 4622 / 5233 = 88% (Warm), not Emergency -> nearby foreground stays protected.
        let act = ctrl.step(fg_off);
        assert!(!matches!(act, MemoryAction::DegradeZone { zone: ResidencyZone::NearbyForeground, .. }));
    }
}

/// Snapshot combining DXGI adapter budgets, shared GPU memory, host physical RAM,
/// process commit, system commit headroom, and frame-generation reservation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BudgetInput {
    pub vram_budget_mb: Option<u32>,
    pub vram_used_mb: Option<u32>,
    pub shared_budget_mb: Option<u32>,
    pub shared_used_mb: Option<u32>,
    /// Remaining *unmeasured* FG reserve from [`crate::exjin::ReserveDecision::net_reserve_mb`].
    /// Already excludes measured FG buffers reflected in `vram_used_mb`, so it is
    /// never discarded when FG is partially initialized.
    pub fg_net_reserve_mb: u32,
    pub ram_free_mb: Option<u32>,
    pub commit_free_mb: Option<u32>,
    pub process_commit_mb: Option<u32>,
}

/// Unified, reversible runtime budget plan emitted by [`ResourceBudgetCoordinator`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BudgetPlan {
    pub vram_headroom_mb: Option<u32>,
    pub host_headroom_mb: Option<u32>,
    /// Recommended idle upload-heap spare cap (`0 | 1 | 2 | 4 | 8`), or `None`
    /// when host headroom and usable shared-memory telemetry are both unavailable.
    pub recommended_upload_spares: Option<usize>,
    /// Recommended `ReadBack`/`Shared` PC heap class in MiB (`32` or `64`), or
    /// `None` when host headroom is unavailable.
    pub recommended_pc_heap_mb: Option<u32>,
    /// Experimental gate for optional predicted pipeline retention only.
    /// The synchronous `PRELOAD_CHECKS` RAM-floor gate remains authoritative.
    pub allow_speculative_preload: bool,
    /// `None` when no usable VRAM, host-headroom, or shared-budget signal is known
    /// (never falsely `Clear` or `Emergency`).
    pub pressure: Option<PressureState>,
}

/// Coordinates GPU VRAM, shared GPU memory, physical RAM, process commit, and
/// system commit headroom with hysteresis, cooldowns, and gradual spare recovery.
#[derive(Default)]
pub struct ResourceBudgetCoordinator {
    last_state: Option<PressureState>,
    last_spares: Option<usize>,
    calm_ticks: u32,
    local_preload_paused: bool,
    local_preload_calm_ticks: u8,
}

impl ResourceBudgetCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn plan(&mut self, input: BudgetInput) -> BudgetPlan {
        // `fg_net_reserve_mb` already excludes measured FG allocations.
        let net_fg_reserve = input.fg_net_reserve_mb;
        let vram_headroom_mb = match (input.vram_budget_mb, input.vram_used_mb) {
            (Some(budget), Some(used)) if budget > 0 => {
                Some(budget.saturating_sub(net_fg_reserve).saturating_sub(used))
            }
            _ => None,
        };
        let host_headroom_mb = match (input.ram_free_mb, input.commit_free_mb) {
            (Some(ram), Some(commit)) => Some(ram.min(commit)),
            (Some(ram), None) => Some(ram),
            (None, Some(commit)) => Some(commit),
            (None, None) => None,
        };
        let shared_usable = matches!(
            (input.shared_budget_mb, input.shared_used_mb),
            (Some(budget), Some(_)) if budget > 0
        );
        let shared_short = matches!(
            (input.shared_budget_mb, input.shared_used_mb),
            (Some(budget), Some(used)) if budget > 0 && used > budget / 4 * 3
        );
        let shared_calm = matches!(
            (input.shared_budget_mb, input.shared_used_mb),
            (Some(budget), Some(used)) if budget > 0 && used <= budget / 2
        );
        let vram_pct = match (input.vram_budget_mb, input.vram_used_mb) {
            (Some(budget), Some(used)) if budget > 0 => {
                let eff = budget.saturating_sub(net_fg_reserve).max(1);
                Some(((u64::from(used) * 100) / u64::from(eff)).min(255) as u8)
            }
            _ => None,
        };
        let host_low = host_headroom_mb.is_some_and(|h| h < DEFAULT_COMMIT_FLOOR_MB);
        let ram_below_floor = input.ram_free_mb.is_some_and(|r| r < DEFAULT_RAM_FLOOR_MB);

        // Only establish a recommendation from measured pressure. A missing
        // sample cannot remove an already established restrictive cap.
        let target_spares = if host_headroom_mb.is_none() && !shared_usable {
            None
        } else if shared_short || host_headroom_mb.is_some_and(|h| h < 1_024) {
            Some(0)
        } else if ram_below_floor || host_low || host_headroom_mb.is_some_and(|h| h < 2_048) {
            Some(1)
        } else if host_headroom_mb.is_some_and(|h| h >= 12_288) && shared_calm {
            Some(8)
        } else if host_headroom_mb.is_some_and(|h| h >= 8_192)
            && shared_calm
            && vram_pct.is_none_or(|p| p <= 87)
        {
            Some(4)
        } else {
            Some(2)
        };

        // Tightening applies immediately; recovery steps up one tier after 2 calm ticks.
        let recommended_upload_spares = match target_spares {
            None => {
                self.calm_ticks = 0;
                self.last_spares.filter(|&n| n < 2)
            }
            Some(target) => {
                let next = match self.last_spares {
                    None => target,
                    Some(prev) if target <= prev => {
                        self.calm_ticks = 0;
                        target
                    }
                    Some(prev) => {
                        self.calm_ticks = self.calm_ticks.saturating_add(1);
                        if self.calm_ticks >= 2 {
                            self.calm_ticks = 0;
                            match prev {
                                0 => 1.min(target),
                                1 => 2.min(target),
                                2 => 4.min(target),
                                _ => target,
                            }
                        } else {
                            prev
                        }
                    }
                };
                self.last_spares = Some(next);
                Some(next)
            }
        };

        let recommended_pc_heap_mb = host_headroom_mb.map(|h| if h < 8_192 { 32 } else { 64 });
        // Optional predictions compete with foreground resources. Pause before
        // the local budget is exhausted, then require two consecutive measured
        // calm windows before admitting new predictions. A missing reading is
        // not proof of recovery; initial unknown telemetry remains unrestricted.
        let local_pressure = vram_pct.is_some_and(|p| p >= 94)
            || vram_headroom_mb.is_some_and(|mb| mb < 256);
        let local_calm = vram_pct.is_some_and(|p| p <= 88)
            && vram_headroom_mb.is_some_and(|mb| mb >= 512);
        if local_pressure {
            self.local_preload_paused = true;
            self.local_preload_calm_ticks = 0;
        } else if self.local_preload_paused {
            if local_calm && !ram_below_floor && !host_low && !shared_short {
                self.local_preload_calm_ticks = self.local_preload_calm_ticks.saturating_add(1);
                if self.local_preload_calm_ticks >= 2 {
                    self.local_preload_paused = false;
                    self.local_preload_calm_ticks = 0;
                }
            } else {
                self.local_preload_calm_ticks = 0;
            }
        }
        let allow_speculative_preload = !ram_below_floor
            && !host_low
            && !shared_short
            && !self.local_preload_paused;

        // Unknown/unusable telemetry stays `None` (never falsely `Clear` or `Emergency`).
        let any_known = vram_pct.is_some() || host_headroom_mb.is_some() || shared_usable;
        let pressure = if !any_known {
            None
        } else if host_headroom_mb.is_some_and(|h| h < 1_024)
            || vram_pct.is_some_and(|p| p >= 100)
        {
            Some(PressureState::Emergency)
        } else if host_headroom_mb.is_some_and(|h| h < 2_048)
            || vram_pct.is_some_and(|p| p >= 96)
        {
            Some(PressureState::Critical)
        } else if shared_short || host_low || vram_pct.is_some_and(|p| p >= 90) {
            Some(PressureState::High)
        } else if vram_pct.is_some_and(|p| p >= 80) || ram_below_floor {
            Some(PressureState::Warm)
        } else {
            Some(PressureState::Clear)
        };
        self.last_state = pressure;

        BudgetPlan {
            vram_headroom_mb,
            host_headroom_mb,
            recommended_upload_spares,
            recommended_pc_heap_mb,
            allow_speculative_preload,
            pressure,
        }
    }

    pub fn last_state(&self) -> Option<PressureState> {
        self.last_state
    }
}

#[cfg(test)]
mod coordinator_tests {
    use super::*;

    #[test]
    fn critical_local_budget_blocks_only_speculative_preload() {
        let mut c = ResourceBudgetCoordinator::new();
        let sample = BudgetInput {
            vram_budget_mb: Some(5_233),
            vram_used_mb: Some(5_269),
            ram_free_mb: Some(8_000),
            commit_free_mb: Some(12_000),
            ..BudgetInput::default()
        };
        assert!(!c.plan(sample).allow_speculative_preload);
        let calm = BudgetInput { vram_used_mb: Some(4_000), ..sample };
        assert!(!c.plan(calm).allow_speculative_preload);
        assert!(!c.plan(BudgetInput { vram_budget_mb: None, ..sample }).allow_speculative_preload);
        assert!(!c.plan(calm).allow_speculative_preload);
        assert!(c.plan(calm).allow_speculative_preload);
        assert!(c.plan(BudgetInput { vram_budget_mb: None, ..sample }).allow_speculative_preload);
    }

    #[test]
    fn prediction_hysteresis_and_host_floor_preserve_foreground_headroom() {
        let mut c = ResourceBudgetCoordinator::new();
        let pressure = BudgetInput {
            vram_budget_mb: Some(5_233),
            vram_used_mb: Some(4_950),
            ram_free_mb: Some(8_000),
            commit_free_mb: Some(12_000),
            ..BudgetInput::default()
        };
        assert!(!c.plan(pressure).allow_speculative_preload);
        let calm = BudgetInput { vram_used_mb: Some(4_500), ..pressure };
        assert!(!c.plan(calm).allow_speculative_preload);
        assert!(!c.plan(pressure).allow_speculative_preload);
        assert!(!c.plan(calm).allow_speculative_preload);
        assert!(c.plan(calm).allow_speculative_preload);
        let host_pressure = BudgetInput { ram_free_mb: Some(3_500), ..calm };
        let plan = c.plan(host_pressure);
        assert_eq!(plan.recommended_upload_spares, Some(1));
        assert!(!plan.allow_speculative_preload);
    }

    #[test]
    fn coordinator_scales_across_6gb_to_24gb_and_preserves_unknown_semantics() {
        let mut c = ResourceBudgetCoordinator::new();

        // All unknown -> pressure & heap/spare overrides are None (never falsely Clear/Emergency or restrictive).
        let unk = c.plan(BudgetInput::default());
        assert_eq!(unk.vram_headroom_mb, None);
        assert_eq!(unk.host_headroom_mb, None);
        assert_eq!(unk.recommended_upload_spares, None);
        assert_eq!(unk.recommended_pc_heap_mb, None);
        assert!(unk.allow_speculative_preload);
        assert_eq!(unk.pressure, None);

        // Unusable zero budget or shared_used without shared_budget must still stay unknown.
        let unusable = c.plan(BudgetInput {
            vram_budget_mb: Some(0),
            vram_used_mb: Some(4_000),
            shared_budget_mb: None,
            shared_used_mb: Some(1_233),
            fg_net_reserve_mb: 200,
            ..BudgetInput::default()
        });
        assert_eq!(unusable.pressure, None);
        assert_eq!(unusable.recommended_upload_spares, None);
        assert_eq!(unusable.recommended_pc_heap_mb, None);

        // VRAM-only telemetry reports VRAM pressure without fabricating host overrides.
        let vram_only = c.plan(BudgetInput {
            vram_budget_mb: Some(6_000),
            vram_used_mb: Some(5_000),
            ..BudgetInput::default()
        });
        assert_eq!(vram_only.pressure, Some(PressureState::Warm));
        assert_eq!(vram_only.recommended_upload_spares, None);
        assert_eq!(vram_only.recommended_pc_heap_mb, None);

        // Owner v0.1.12 RTX 3050 6 GB / 16 GB RAM snapshot (full unmeasured FG net reserve).
        let laptop = c.plan(BudgetInput {
            vram_budget_mb: Some(5_233),
            vram_used_mb: Some(4_950),
            shared_budget_mb: Some(8_192),
            shared_used_mb: Some(1_233),
            fg_net_reserve_mb: 283,
            ram_free_mb: Some(643),
            commit_free_mb: Some(2_875),
            process_commit_mb: Some(16_780),
        });
        assert_eq!(laptop.vram_headroom_mb, Some(0));
        assert_eq!(laptop.recommended_upload_spares, Some(0));
        assert_eq!(laptop.recommended_pc_heap_mb, Some(32));
        assert!(!laptop.allow_speculative_preload);
        assert_eq!(laptop.pressure, Some(PressureState::Emergency));

        // Partial FG initialization (e.g. gross=283, already_measured=200 => net_reserve=83):
        // Coordinator retains the exact 83 MiB unmeasured demand (neither 0 nor 283).
        let mut c2 = ResourceBudgetCoordinator::new();
        let partial_fg = c2.plan(BudgetInput {
            vram_budget_mb: Some(5_233),
            vram_used_mb: Some(5_000),
            fg_net_reserve_mb: 83,
            ..BudgetInput::default()
        });
        assert_eq!(partial_fg.vram_headroom_mb, Some(150));
        assert_eq!(partial_fg.pressure, Some(PressureState::Critical));

        // Gradual recovery from 0 -> 1 -> 2 -> 4 -> 8 (never jumps 0 -> 8 in one tick).
        let ample = BudgetInput {
            vram_budget_mb: Some(23_000),
            vram_used_mb: Some(10_500),
            shared_budget_mb: Some(16_384),
            shared_used_mb: Some(800),
            fg_net_reserve_mb: 400,
            ram_free_mb: Some(18_000),
            commit_free_mb: Some(20_000),
            process_commit_mb: Some(9_000),
        };
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(0)); // calm 1
        // Unknown sample in between retains the restrictive cap and breaks
        // the calm streak. Two consecutive measured samples are required.
        assert_eq!(c.plan(BudgetInput::default()).recommended_upload_spares, Some(0));
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(0)); // new calm 1
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(1)); // calm 2 -> step 0->1
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(1));
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(2));
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(2));
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(4));
        assert_eq!(c.plan(ample).recommended_upload_spares, Some(4));
        let settled = c.plan(ample);
        assert_eq!(settled.recommended_upload_spares, Some(8));
        assert_eq!(settled.recommended_pc_heap_mb, Some(64));
        assert!(settled.allow_speculative_preload);
        assert_eq!(settled.pressure, Some(PressureState::Clear));
    }

    #[test]
    fn governor_matrix_4gb_to_24gb_gpu_by_8gb_to_64gb_ram_and_fence_safety() {
        // Fence safety: active GPU refs or unsignaled fences can never be reclaimed.
        assert!(!can_reclaim_after_fence(12, 11, 0));
        assert!(!can_reclaim_after_fence(12, 12, 1));
        assert!(can_reclaim_after_fence(12, 12, 0));
        assert!(can_reclaim_after_fence(12, 15, 0));

        // 6 GPU budgets x 4 system RAM tiers = 24 deterministic scenarios.
        let gpus_mb = [4_096u32, 6_144, 8_192, 12_288, 16_384, 24_576];
        let rams_mb = [8_192u32, 16_384, 32_768, 65_536];
        for gpu_mb in gpus_mb {
            let budget_mb = (gpu_mb * 85) / 100;
            for ram_mb in rams_mb {
                let ram_free_mb = ram_mb / 3;
                let commit_free_mb = ram_mb / 2;
                let mut coord = ResourceBudgetCoordinator::new();
                // Moderate load (70% of assigned budget): never panics, always reports pressure.
                let moderate = coord.plan(BudgetInput {
                    vram_budget_mb: Some(budget_mb),
                    vram_used_mb: Some((budget_mb * 70) / 100),
                    shared_budget_mb: Some(ram_mb / 2),
                    shared_used_mb: Some(512),
                    fg_net_reserve_mb: 160,
                    ram_free_mb: Some(ram_free_mb),
                    commit_free_mb: Some(commit_free_mb),
                    process_commit_mb: Some(ram_mb / 4),
                });
                assert!(moderate.pressure.is_some());
                assert!(moderate.vram_headroom_mb.is_some());

                // High VRAM load under step_governor(..., false) never degrades quality zones.
                let mut gov = MemoryPolicyController::new(MemoryConfig::default());
                let sample = MemorySample {
                    vram_used_mb: budget_mb + 256,
                    vram_effective_budget_mb: budget_mb,
                    ram_free_mb: Some(ram_free_mb),
                    commit_free_mb: Some(commit_free_mb),
                    elapsed_ms: 56,
                    ..MemorySample::default()
                };
                let act = gov.step_governor(sample, false);
                assert!(!matches!(act, MemoryAction::DegradeZone { .. }));
                assert_eq!(gov.zones(), ZoneDrops::default());
            }
        }

        // Device-loss / zero budget returns Hold safely without panicking or fabricating pressure.
        let mut gov = MemoryPolicyController::new(MemoryConfig::default());
        assert_eq!(
            gov.step_governor(
                MemorySample {
                    vram_used_mb: 1_024,
                    vram_effective_budget_mb: 0,
                    ..MemorySample::default()
                },
                false
            ),
            MemoryAction::Hold
        );
        let mut coord = ResourceBudgetCoordinator::new();
        assert_eq!(
            coord.plan(BudgetInput {
                vram_budget_mb: Some(0),
                vram_used_mb: Some(0),
                ..BudgetInput::default()
            }).pressure,
            None
        );
    }

    #[test]
    fn sustained_pressure_unknown_vram_and_recovery_sequence() {
        let cfg = MemoryConfig {
            raise_frames: 3,
            min_calm_frames: 4,
            min_frames_between_recoveries: 4,
            base_recovery_ms: 400,
            max_recovery_ms: 2_000,
            ..MemoryConfig::default()
        };
        let mut gov = MemoryPolicyController::new(cfg);

        // 1. Unknown DXGI VRAM with healthy host RAM: stays Hold & Clear (never fakes 0%).
        let healthy_host = MemorySample {
            ram_free_mb: Some(8_000),
            commit_free_mb: Some(10_000),
            elapsed_ms: 250,
            ..MemorySample::default()
        };
        assert_eq!(
            gov.step_with_optional_vram(None, None, None, healthy_host, false),
            MemoryAction::Hold
        );
        assert_eq!(gov.state(), PressureState::Clear);
        assert!(!gov.preloads_paused());

        // 2. Unknown DXGI VRAM with low host RAM: pauses preloads, then reclaims temp uploads.
        let low_ram = MemorySample {
            ram_free_mb: Some(2_000),
            commit_free_mb: Some(5_000),
            reclaimable_temp_mb: 128,
            elapsed_ms: 250,
            ..MemorySample::default()
        };
        assert_eq!(
            gov.step_with_optional_vram(None, None, None, low_ram, false),
            MemoryAction::PausePreloads
        );
        assert!(gov.preloads_paused());
        assert_eq!(
            gov.step_with_optional_vram(None, None, None, low_ram, false),
            MemoryAction::ReclaimCompletedUploads
        );

        // 3. Repeated high DXGI pressure (92% effective with FG reserve subtracted):
        //    under allow_quality_degrade=false, never emits DegradeZone or chokes High pressure.
        let high_base = MemorySample {
            fg_reserve_mb: 283,
            ram_free_mb: Some(7_000),
            commit_free_mb: Some(9_000),
            elapsed_ms: 250,
            ..MemorySample::default()
        };
        for _ in 0..5 {
            let act = gov.step_with_optional_vram(Some(4_700), Some(5_233), Some(100), high_base, false);
            assert!(!matches!(act, MemoryAction::DegradeZone { .. }));
            assert_eq!(gov.zones(), ZoneDrops::default());
        }
        assert_eq!(gov.state(), PressureState::High);

        // 4. Unknown DXGI sample mid-pressure must NOT reset state or advance calm recovery.
        assert_eq!(
            gov.step_with_optional_vram(None, None, None, healthy_host, false),
            MemoryAction::Hold
        );
        assert_eq!(gov.state(), PressureState::High);

        // 5. Calm sequence steps smoothly back down to Clear with hysteresis.
        for _ in 0..8 {
            let _ = gov.step_with_optional_vram(Some(2_500), Some(5_233), Some(0), high_base, false);
        }
        assert_eq!(gov.state(), PressureState::Clear);
        assert!(gov.recoveries() >= 1);
    }
}
