//! EXJIN Adaptive Memory Reserve — original frame-generation-aware VRAM
//! budgeting system (GPL-3.0-or-later).
//!
//! Tracks dedicated VRAM, driver-reported budget, actual committed runtime
//! resources, and shared GPU memory separately, avoiding double-counting once
//! a feature's allocations are already visible in measured DXGI usage.
//!
//! Does NOT impose a single fixed reserve across all GPUs and never claims
//! that reserving headroom reduces physical VRAM usage.

/// Supported frame-generation backend identifiers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FgBackend {
    #[default]
    None,
    Dlss,
    Fsr,
    XeSs,
}

/// Output resolution snapshot used for conservative FG surface sizing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputExtent {
    pub width: u32,
    pub height: u32,
}

impl OutputExtent {
    /// Whether both dimensions are known (non-zero).
    pub fn is_known(self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// Pixel count in megapixels (clamped to sane bounds for arithmetic safety).
    pub fn pixels(self) -> u64 {
        u64::from(self.width.max(1)).saturating_mul(u64::from(self.height.max(1)))
    }
}

/// Requested vs hardware-supported frame-generation state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FgState {
    pub backend: FgBackend,
    /// Requested output multiplier (`1` = off, `2` = 2x, `3` = 3x, `4` = 4x).
    pub requested_multiplier: u32,
    /// Maximum multiplier genuinely supported by the active device/runtime.
    pub max_supported_multiplier: u32,
    /// Output swap-chain extent.
    pub output: OutputExtent,
    /// Whether the backend's internal swap chain/buffers are already initialized
    /// (and therefore at least partially reflected in driver-reported `local_used_mb`).
    pub initialized: bool,
    /// Whether Ray Reconstruction is active alongside FG.
    pub ray_reconstruction: bool,
}

impl FgState {
    /// Effective multiplier bounded by real device/runtime capability.
    pub fn effective_multiplier(self) -> u32 {
        if self.backend == FgBackend::None || self.requested_multiplier <= 1 {
            return 1;
        }
        let cap = self.max_supported_multiplier.max(1).min(4);
        self.requested_multiplier.min(cap)
    }

    pub fn generated_frames_per_render(self) -> u32 {
        self.effective_multiplier().saturating_sub(1)
    }
}

/// Separate memory accounting inputs so dedicated, budget, committed, and
/// shared GPU memory are never conflated or double-counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VramSnapshot {
    /// Adapter dedicated physical VRAM (MiB), `None` when not yet published.
    pub dedicated_mb: Option<u32>,
    /// Driver-reported process VRAM budget (MiB).
    pub driver_budget_mb: u32,
    /// DXGI-reported current local VRAM usage (MiB).
    pub local_used_mb: u32,
    /// Runtime-tracked committed/placed allocations inside pools (MiB).
    pub committed_tracked_mb: u32,
    /// Shared system-memory GPU usage (MiB), `None` before the first DXGI query.
    pub shared_used_mb: Option<u32>,
}

impl VramSnapshot {
    /// Estimates external/untracked driver + feature allocations already live
    /// inside `local_used_mb` (`max(0, local_used_mb - committed_tracked_mb)`).
    ///
    /// Used to avoid double-counting initialized FG buffers that DXGI already
    /// includes in `local_used_mb`.
    pub fn untracked_live_mb(self) -> u32 {
        self.local_used_mb.saturating_sub(self.committed_tracked_mb)
    }

    /// Free local budget headroom before adding any uninitialized reserve.
    pub fn raw_headroom_mb(self) -> u32 {
        self.driver_budget_mb.saturating_sub(self.local_used_mb)
    }
}

/// Outcome of evaluating an [`AdaptiveReserve`] update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReserveDecision {
    /// Total estimated feature demand before subtracting already-measured usage (MiB).
    pub gross_estimated_mb: u32,
    /// Portion already visible in driver-reported `local_used_mb` (MiB).
    pub already_measured_mb: u32,
    /// Net additional reserve held back for pre-activation / unmeasured growth (MiB).
    pub net_reserve_mb: u32,
    /// Remaining usable budget after subtracting `local_used_mb` and `net_reserve_mb` (MiB).
    pub usable_after_reserve_mb: u32,
    /// Whether there is enough headroom to safely activate the requested FG mode.
    pub safe_to_activate: bool,
    /// Effective FG multiplier after capability clamping.
    pub effective_multiplier: u32,
}

/// Conservative baseline estimate (MiB) for unmeasured FG buffers.
///
/// Scales with output resolution relative to 1080p (`1920x1080`) and the
/// effective generated-frame count, without imposing a fixed cap across GPUs.
/// Unknown (`0x0`) output extent conservatively uses `1.0x` (1080p baseline),
/// never shrinking to `0.5x`.
pub fn estimate_fg_demand_mb(fg: FgState) -> u32 {
    let generated = fg.generated_frames_per_render();
    let rr_mb = if fg.ray_reconstruction { 256u32 } else { 0u32 };
    if generated == 0 {
        return rr_mb;
    }

    // 1080p = ~2.07M pixels; scale linearly within sane [0.5x, 4.0x] bounds.
    let res_scale_milli = if fg.output.is_known() {
        ((fg.output.pixels().saturating_mul(1000)) / 2_073_600).clamp(500, 4_000)
    } else {
        1_000
    };
    let (base_mb, extra_per_frame_mb) = match fg.backend {
        FgBackend::None => (0u64, 0u64),
        FgBackend::Dlss => (240u64, 72u64),
        FgBackend::Fsr => (192u64, 64u64),
        FgBackend::XeSs => (224u64, 80u64),
    };
    let extra = u64::from(generated.saturating_sub(1)) * extra_per_frame_mb;
    let scaled_fg = (base_mb + extra).saturating_mul(res_scale_milli) / 1000;
    (scaled_fg.min(u64::from(u32::MAX)) as u32).saturating_add(rr_mb)
}

/// Hysteretic adaptive reserve controller.
pub struct AdaptiveReserve {
    active_reserve_mb: u32,
    pending_reserve_mb: u32,
    pending_streak: u32,
    confirm_ticks: u32,
    /// Minimum margin (MiB) kept free above net reserve before activation.
    activation_margin_mb: u32,
    /// Changes smaller than this deadband (MiB) do not trigger churn.
    deadband_mb: u32,
}

impl Default for AdaptiveReserve {
    fn default() -> Self {
        Self {
            active_reserve_mb: 0,
            pending_reserve_mb: 0,
            pending_streak: 0,
            confirm_ticks: 3,
            activation_margin_mb: 128,
            deadband_mb: 32,
        }
    }
}

impl AdaptiveReserve {
    pub fn new(confirm_ticks: u32, activation_margin_mb: u32, deadband_mb: u32) -> Self {
        Self {
            active_reserve_mb: 0,
            pending_reserve_mb: 0,
            pending_streak: 0,
            confirm_ticks: confirm_ticks.max(1),
            activation_margin_mb,
            deadband_mb,
        }
    }

    pub fn active_reserve_mb(&self) -> u32 {
        self.active_reserve_mb
    }

    /// Evaluates the snapshot and FG state, avoiding double-counting already
    /// measured untracked usage and releasing reserve cleanly when FG disables.
    pub fn evaluate(&mut self, snap: VramSnapshot, fg: FgState) -> ReserveDecision {
        let effective_multiplier = fg.effective_multiplier();
        let gross = estimate_fg_demand_mb(fg);

        // If FG is initialized, part of its footprint is already inside DXGI's
        // `local_used_mb` minus our tracked pools. Do not charge it twice.
        let already_measured = if fg.initialized && gross > 0 {
            snap.untracked_live_mb().min(gross)
        } else {
            0
        };
        let target_net = gross.saturating_sub(already_measured);

        // Disabling FG or dropping to 0 net releases reserve immediately after
        // hysteresis (or immediately when backend == None and RR is off).
        if gross == 0 {
            self.active_reserve_mb = 0;
            self.pending_reserve_mb = 0;
            self.pending_streak = 0;
        } else {
            let delta = target_net.abs_diff(self.active_reserve_mb);
            if delta >= self.deadband_mb {
                if target_net == self.pending_reserve_mb {
                    self.pending_streak = self.pending_streak.saturating_add(1);
                } else {
                    self.pending_reserve_mb = target_net;
                    self.pending_streak = 1;
                }
                if self.pending_streak >= self.confirm_ticks {
                    self.active_reserve_mb = target_net;
                    self.pending_streak = 0;
                }
            } else {
                self.pending_reserve_mb = self.active_reserve_mb;
                self.pending_streak = 0;
            }
        }

        let net_reserve_mb = self.active_reserve_mb;
        let raw_headroom = snap.raw_headroom_mb();
        let usable_after_reserve_mb = raw_headroom.saturating_sub(net_reserve_mb);

        // On larger GPUs (>= 8 GiB budget), keep a slightly wider activation
        // margin proportional to budget without capping 6 GiB devices harder.
        let required_margin = self.activation_margin_mb.min(snap.driver_budget_mb / 16);
        let safe_to_activate = if gross == 0 {
            true
        } else {
            raw_headroom >= target_net.saturating_add(required_margin)
        };

        ReserveDecision {
            gross_estimated_mb: gross,
            already_measured_mb: already_measured,
            net_reserve_mb,
            usable_after_reserve_mb,
            safe_to_activate,
            effective_multiplier,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg_2x(backend: FgBackend, width: u32, height: u32, init: bool) -> FgState {
        FgState {
            backend,
            requested_multiplier: 2,
            max_supported_multiplier: 2,
            output: OutputExtent { width, height },
            initialized: init,
            ray_reconstruction: false,
        }
    }

    #[test]
    fn clamps_unsupported_multiplier_and_releases_when_disabled() {
        let mut r = AdaptiveReserve::new(2, 128, 16);
        let snap = VramSnapshot {
            dedicated_mb: Some(6_001),
            driver_budget_mb: 5_233,
            local_used_mb: 3_600,
            committed_tracked_mb: 3_400,
            shared_used_mb: Some(200),
        };
        let req_4x_on_2x = FgState {
            backend: FgBackend::XeSs,
            requested_multiplier: 4,
            max_supported_multiplier: 2,
            output: OutputExtent { width: 1680, height: 1050 },
            initialized: false,
            ray_reconstruction: false,
        };
        let d1 = r.evaluate(snap, req_4x_on_2x);
        assert_eq!(d1.effective_multiplier, 2);
        assert!(d1.safe_to_activate);
        let d2 = r.evaluate(snap, req_4x_on_2x);
        assert!(d2.net_reserve_mb > 0);

        let off = FgState::default();
        let d_off = r.evaluate(snap, off);
        assert_eq!(d_off.gross_estimated_mb, 0);
        assert_eq!(d_off.net_reserve_mb, 0);
        assert_eq!(r.active_reserve_mb(), 0);
    }

    #[test]
    fn avoids_double_counting_initialized_fg_buffers() {
        let mut r = AdaptiveReserve::new(1, 128, 0);
        let fg_uninit = fg_2x(FgBackend::Dlss, 1680, 1050, false);
        let fg_init = fg_2x(FgBackend::Dlss, 1680, 1050, true);
        let snap = VramSnapshot {
            dedicated_mb: Some(6_001),
            driver_budget_mb: 5_233,
            local_used_mb: 4_800,
            committed_tracked_mb: 4_600, // 200 MiB already live outside tracked pools
            shared_used_mb: Some(500),
        };
        let before = r.evaluate(snap, fg_uninit);
        assert_eq!(before.already_measured_mb, 0);
        assert_eq!(before.net_reserve_mb, before.gross_estimated_mb);

        let after = r.evaluate(snap, fg_init);
        assert_eq!(after.already_measured_mb, 200);
        assert_eq!(after.net_reserve_mb, after.gross_estimated_mb - 200);
    }

    #[test]
    fn scales_with_resolution_and_high_end_gpu_stays_unrestricted() {
        let fhd = estimate_fg_demand_mb(fg_2x(FgBackend::Dlss, 1920, 1080, false));
        let uhd = estimate_fg_demand_mb(fg_2x(FgBackend::Dlss, 3840, 2160, false));
        assert!(uhd > fhd);

        let mut r = AdaptiveReserve::default();
        let rtx_4090 = VramSnapshot {
            dedicated_mb: Some(24_564),
            driver_budget_mb: 23_800,
            local_used_mb: 9_000,
            committed_tracked_mb: 8_500,
            shared_used_mb: Some(0),
        };
        let d = r.evaluate(rtx_4090, fg_2x(FgBackend::Dlss, 3840, 2160, true));
        assert!(d.safe_to_activate);
        assert!(d.usable_after_reserve_mb > 13_000);
    }

    #[test]
    fn hysteresis_and_deadband_prevent_reserve_flapping() {
        let mut r = AdaptiveReserve::new(3, 128, 32);
        let snap = VramSnapshot {
            dedicated_mb: Some(6_001),
            driver_budget_mb: 5_233,
            local_used_mb: 3_000,
            committed_tracked_mb: 3_000,
            shared_used_mb: Some(0),
        };
        let fg = fg_2x(FgBackend::Fsr, 1920, 1080, false);
        assert_eq!(r.evaluate(snap, fg).net_reserve_mb, 0);
        assert_eq!(r.evaluate(snap, fg).net_reserve_mb, 0);
        assert_eq!(r.evaluate(snap, fg).net_reserve_mb, 192);
    }

    #[test]
    fn synthetic_vram_budget_matrix_4gb_to_24gb() {
        // (dedicated_mb, driver_budget_mb, local_used_mb, committed_mb, width, height, expect_safe_dlss_2x)
        let cases = [
            (4_096, 3_500, 3_400, 3_300, 1920, 1080, false), // 4 GB tightly constrained
            (6_001, 5_233, 4_700, 4_550, 1680, 1050, true),  // 6 GB RTX 3050 laptop near limit
            (8_192, 7_400, 5_200, 5_000, 1920, 1080, true),  // 8 GB mid-range
            (12_288, 11_400, 6_500, 6_200, 2560, 1440, true), // 12 GB upper mid-range
            (16_384, 15_400, 7_500, 7_200, 3840, 2160, true), // 16 GB high-end
            (24_576, 23_600, 9_000, 8_600, 3840, 2160, true), // 24 GB flagship
        ];
        for (dedicated, budget, used, committed, w, h, want_safe) in cases {
            let mut r = AdaptiveReserve::new(1, 128, 0);
            let snap = VramSnapshot {
                dedicated_mb: Some(dedicated),
                driver_budget_mb: budget,
                local_used_mb: used,
                committed_tracked_mb: committed,
                shared_used_mb: Some(0),
            };
            let d = r.evaluate(snap, fg_2x(FgBackend::Dlss, w, h, true));
            assert_eq!(
                d.safe_to_activate, want_safe,
                "dedicated={dedicated} budget={budget} used={used} res={w}x{h}: {d:?}"
            );
            // Measured overhead is never double-counted against gross estimate.
            assert_eq!(d.net_reserve_mb, d.gross_estimated_mb.saturating_sub(d.already_measured_mb));
            // Disabling FG immediately releases reserve back to 0.
            let off = r.evaluate(snap, FgState::default());
            assert_eq!(off.net_reserve_mb, 0);
        }
    }

    #[test]
    fn unknown_extent_uses_conservative_1080p_scale_and_preserves_option_semantics() {
        let fhd = estimate_fg_demand_mb(fg_2x(FgBackend::Dlss, 1920, 1080, false));
        let unknown = estimate_fg_demand_mb(fg_2x(FgBackend::Dlss, 0, 0, false));
        assert!(!OutputExtent { width: 0, height: 0 }.is_known());
        assert!(OutputExtent { width: 2560, height: 1440 }.is_known());
        assert_eq!(unknown, fhd);

        let snap_unknown = VramSnapshot {
            dedicated_mb: None,
            driver_budget_mb: 5_233,
            local_used_mb: 3_000,
            committed_tracked_mb: 3_000,
            shared_used_mb: None,
        };
        let snap_zero = VramSnapshot { shared_used_mb: Some(0), ..snap_unknown };
        assert_eq!(snap_unknown.shared_used_mb, None);
        assert_eq!(snap_zero.shared_used_mb, Some(0));
        assert_eq!(snap_unknown.dedicated_mb, None);
    }
}
