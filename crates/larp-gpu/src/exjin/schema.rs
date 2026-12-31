//! EXJIN versioned telemetry contract (`schema_version = 1`, GPL-3.0-or-later).
//!
//! Coordinates directly with Antigravity_FK's launcher parser
//! (`launcher/src-tauri/src/exjin/telemetry.rs`) while adding explicit
//! controller mode, frame-generation separation, reserve vs measured overhead,
//! dropped sample count, measurement overhead, and applied actions.
//!
//! Unavailable measurements are strictly represented as `None` (`null` in JSON,
//! `unknown` in key=value logs) — never fabricated.

/// Current telemetry contract schema version.
pub const TELEMETRY_SCHEMA_VERSION: u32 = 1;

/// Runtime mode reported in telemetry (`off` | `observe` | `experimental`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControllerMode {
    #[default]
    Off,
    Observe,
    Experimental,
}

impl ControllerMode {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("observe" | "log" | "1") => Self::Observe,
            Some("experimental" | "exp") => Self::Experimental,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Observe => "observe",
            Self::Experimental => "experimental",
        }
    }
}

/// Complete, versioned telemetry payload emitted per Pulse window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TelemetrySnapshotV1 {
    pub schema_version: u32,
    pub controller_mode: ControllerMode,
    pub frames: u64,
    // Disjoint reporting window metadata.
    pub window_id: u64,
    pub window_samples: usize,
    pub window_start_frame: u64,
    pub window_end_frame: u64,
    pub window_mode: &'static str,
    pub warmup: bool,
    // Separate native vs generated vs displayed frame rates.
    pub native_fps: f64,
    pub generated_fps: Option<f64>,
    pub displayed_fps: Option<f64>,
    // Native frame-time percentiles and hitch counts (ms).
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub jitter_ms: f64,
    pub stalls_50: usize,
    pub stalls_100: usize,
    pub stalls_250: usize,
    // Wait/work averages (ms, overlapping).
    pub thin_inline_ms: f64,
    pub thin_sleep_ms: f64,
    pub thin_close_ms: f64,
    /// Approximate graphics-queue command-list duration (ms/frame), merged non-overlapping.
    /// Not a proven per-pass GPU execution timer; landed spans can finish 1-2 frames late.
    pub gpu_exec_ms: Option<f64>,
    /// Approximate compute-queue command-list duration (ms/frame), merged non-overlapping.
    pub compute_exec_ms: Option<f64>,
    /// `"disabled"` or `"list_span_approx"`.
    pub gpu_exec_mode: &'static str,
    /// `"none"` or `"landed_window"` (spans grouped by landing window, not submission frame).
    pub gpu_exec_alignment: &'static str,
    /// True if overflow, contention drops, failed drain lock, or stale-window discard occurred.
    pub gpu_exec_incomplete: bool,
    /// Valid command-list timestamp spans collected across queues in this window.
    pub gpu_exec_span_count: u64,
    /// Spans dropped on lock contention (counted lock-free).
    pub gpu_exec_contention_drops: u64,
    /// GPU timestamp spans dropped due to cap overflow or contention in this window.
    pub gpu_exec_dropped_spans: u64,
    /// Lowest engine frame counter observed among landed spans in this window.
    pub gpu_exec_min_frame: Option<u64>,
    /// Highest engine frame counter observed among landed spans in this window.
    pub gpu_exec_max_frame: Option<u64>,
    pub gpu_wait_ms: f64,
    pub present_ms: f64,
    pub residency_ms: f64,
    // Memory accounting (MiB, None when unavailable).
    pub vram_peak_mb: Option<u32>,
    pub vram_budget_min_mb: Option<u32>,
    pub shared_gpu_mem_mb: Option<u32>,
    pub fg_backend: &'static str,
    pub fg_effective_multiplier: u32,
    pub fg_reserve_mb: Option<u32>,
    pub fg_memory_overhead_mb: Option<u32>,
    pub ram_free_min_mb: Option<u32>,
    pub commit_free_min_mb: Option<u32>,
    pub process_working_set_mb: Option<u32>,
    pub process_commit_mb: Option<u32>,
    pub pressure_max: u32,
    pub raises: u32,
    pub recoveries: u32,
    // Telemetry quality & overhead.
    pub dropped_samples: u64,
    pub pulse_overhead_us: u64,
    pub applied_actions: Vec<String>,
    // Phase 4 expanded diagnostics (strictly additive; None/"unknown" when unmeasured).
    pub mean_ms: f64,
    pub low_1pct_fps: Option<f64>,
    pub low_01pct_fps: Option<f64>,
    pub prep_ms: f64,
    pub pso_wait_ms: f64,
    pub dominant_spike_cause: &'static str,
    pub gpu_exec_coverage_pct: Option<f64>,
    pub frame_pacing_mode: &'static str,
    pub frame_pacing_effective: &'static str,
    // v0.1.14 additive diagnostics (strictly optional; None/"unknown" when unmeasured).
    /// Spans dropped due to per-queue cap overflow (subset of `gpu_exec_dropped_spans`).
    pub gpu_exec_overflow_drops: u64,
    /// Marked command lists skipped at landing because timestamps were missing/mismatched.
    pub gpu_exec_skipped_lists: u64,
    /// DXGI adapter-wide `LOCAL` GPU memory usage (MiB), distinct from title pool `vram_peak_mb`.
    pub adapter_vram_used_mb: Option<u32>,
    /// DXGI adapter-wide `LOCAL` GPU memory budget (MiB), distinct from title pool `vram_budget_min_mb`.
    pub adapter_vram_budget_mb: Option<u32>,
    /// Adapter physical dedicated VRAM (MiB), `Some(0)` if UMA/zero, `None` before adapter query.
    pub adapter_vram_dedicated_mb: Option<u32>,
    /// XeSS FG proxy presents observed in this window (`None` when inactive).
    pub xefg_presents: Option<u64>,
    pub xefg_untagged: Option<u64>,
    pub xefg_pauses: Option<u64>,
    pub xefg_failed: Option<u64>,
    pub xefg_sleep_ms: Option<f64>,
    pub xefg_sleep_max_ms: Option<f64>,
    pub xefg_last_result: Option<i32>,
    pub xefg_last_enabled: Option<bool>,
    // v0.1.14 P0 contract completion (additive; None/"unknown" when unmeasured).
    /// Runtime session phase (`steady_gameplay|loading|settings_transition|pause|menu|mixed|unknown`).
    pub phase: &'static str,
    /// Internal game texture-pool usage (MiB), explicit alias of legacy `vram_peak_mb`.
    pub title_pool_used_mb: Option<u32>,
    /// Internal game texture-pool budget (MiB), explicit alias of legacy `vram_budget_min_mb`.
    pub title_pool_budget_mb: Option<u32>,
    /// Spans whose recording frame lay outside `[window_start_frame, window_end_frame]`.
    pub gpu_exec_out_of_window_spans: u64,
    /// Successful XeSS `GetLastPresentStatus` calls reporting `frames_presented == 0`.
    pub xefg_invalid_status: Option<u64>,
    /// Presents returning a valid `frames_presented >= 1` count (denominator for `displayed_fps`).
    pub xefg_shown_valid_presents: Option<u64>,
    /// Average storage read latency (ms) and oldest active wait (ms) from `stream_diag`.
    pub stream_read_avg_ms: Option<f64>,
    pub stream_q_oldest_ms: Option<u64>,
    pub stream_late_resources: Option<u64>,
    pub stream_missing_resources: Option<u64>,
    // v0.1.14 review integration fields (additive; None/"unknown" when unmeasured).
    /// Live `FlowScheduler` sustainable deadline estimate (ms), `None` before observations.
    pub flow_deadline_ms: Option<f64>,
    /// Live `FlowScheduler` spike-active state (`None` before observations).
    pub flow_spike_active: Option<bool>,
    /// Active limiter owner (`none|engine_flip_pacer|dxgi_vsync|xess_fg_proxy|dlss_fg_pacer|reflex_limit|adaptive_yield`).
    pub flow_owner: &'static str,
    /// XeSS FG telemetry events dropped due to `try_lock()` contention.
    pub xefg_telemetry_drops: Option<u64>,
    // v0.1.15 independent authority, session identity & runtime setting acks (additive).
    /// Whether telemetry snapshot emission is explicitly active (independent of `controller_mode`).
    pub telemetry_active: bool,
    /// Effective scheduling policy mode (`off|observe|advisory`).
    pub policy_mode: &'static str,
    /// Build identifier from `VODKA_BUILD_ID` (`"unknown"` when unset at compile time).
    pub build_fingerprint: &'static str,
    /// Unique per-process session identifier (`sess-<pid>-<unix_ms>`).
    pub session_id: &'static str,
    /// Actual runtime-acknowledged key/value pairs recorded on startup and live apply.
    pub settings_ack: Vec<(String, String)>,
    /// Monotonic sequence counter incremented on every `settings_ack` update so
    /// stale or unchanged snapshots cannot be mistaken for new confirmations.
    pub settings_ack_seq: u64,
}

/// Lifecycle state for per-setting runtime acknowledgments.
/// Never asserts that a setting is visually effective merely because it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingAckState {
    /// Parsed/received by the runtime, not yet written to its consumer.
    Received,
    /// Written to the live target/config block (not yet proven visually effective).
    Written,
    /// Applied to an immutable startup `OnceLock` or verified non-visual runtime flag.
    Applied,
    /// Independently verified effective by the active runtime subsystem.
    Effective,
    /// Changed live after startup; requires a renderer/frame reset to take effect.
    PendingReset,
    /// Changed live after startup; requires restarting the process to take effect.
    PendingRestart,
    /// No active/available runtime consumer or required build hook on this binary.
    Unsupported,
}

impl SettingAckState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Received => "received",
            Self::Written => "written",
            Self::Applied => "applied",
            Self::Effective => "effective",
            Self::PendingReset => "pending_reset",
            Self::PendingRestart => "pending_restart",
            Self::Unsupported => "unsupported",
        }
    }
}

fn fmt_opt_u32(v: Option<u32>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| n.to_string())
}

fn fmt_opt_u64(v: Option<u64>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| n.to_string())
}

fn fmt_opt_i32(v: Option<i32>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| n.to_string())
}

fn fmt_opt_bool(v: Option<bool>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |b| b.to_string())
}

fn fmt_opt_f64_2(v: Option<f64>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| format!("{n:.2}"))
}

fn json_opt_u32(v: Option<u32>) -> String {
    v.map_or_else(|| "null".to_owned(), |n| n.to_string())
}

fn json_opt_u64(v: Option<u64>) -> String {
    v.map_or_else(|| "null".to_owned(), |n| n.to_string())
}

fn json_opt_i32(v: Option<i32>) -> String {
    v.map_or_else(|| "null".to_owned(), |n| n.to_string())
}

fn json_opt_bool(v: Option<bool>) -> String {
    v.map_or_else(|| "null".to_owned(), |b| b.to_string())
}

fn json_opt_f64(v: Option<f64>) -> String {
    v.map_or_else(|| "null".to_owned(), |n| format!("{n:.2}"))
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

impl TelemetrySnapshotV1 {
    /// Emits a backward-compatible key=value log line preserving every key
    /// consumed by FK's `launcher/src-tauri/src/exjin/telemetry.rs` parser.
    pub fn to_log_line(&self) -> String {
        let gen_fps = self.generated_fps.map_or_else(|| "unknown".to_owned(), |v| format!("{v:.1}"));
        let disp_fps = self.displayed_fps.map_or_else(|| "unknown".to_owned(), |v| format!("{v:.1}"));
        let low1 = self.low_1pct_fps.map_or_else(|| "unknown".to_owned(), |v| format!("{v:.1}"));
        let low01 = self.low_01pct_fps.map_or_else(|| "unknown".to_owned(), |v| format!("{v:.1}"));
        let cov = self.gpu_exec_coverage_pct.map_or_else(|| "unknown".to_owned(), |v| format!("{v:.1}"));
        let spike_cause = if self.dominant_spike_cause.is_empty() { "unknown" } else { self.dominant_spike_cause };
        let fp_mode = if self.frame_pacing_mode.is_empty() { "default" } else { self.frame_pacing_mode };
        let fp_eff = if self.frame_pacing_effective.is_empty() { "baseline" } else { self.frame_pacing_effective };
        let phase = if self.phase.is_empty() { "unknown" } else { self.phase };
        let flow_owner = if self.flow_owner.is_empty() { "unknown" } else { self.flow_owner };
        let window_mode = if self.window_mode.is_empty() { "unknown" } else { self.window_mode };
        let gpu_mode = if self.gpu_exec_mode.is_empty() { "disabled" } else { self.gpu_exec_mode };
        let gpu_align = if self.gpu_exec_alignment.is_empty() { "none" } else { self.gpu_exec_alignment };
        let actions = if self.applied_actions.is_empty() {
            "none".to_owned()
        } else {
            self.applied_actions.join(",")
        };
        format!(
            "schema_version={} controller_mode={} frames={} real_fps={:.1} generated_fps={} displayed_fps={} \
             p50_ms={:.1} p95_ms={:.1} p99_ms={:.1} max_ms={:.1} jitter_ms={:.1} \
             stalls_50={} stalls_100={} stalls_250={} \
             thin_inline_ms={:.2} thin_sleep_ms={:.2} thin_close_ms={:.2} gpu_wait_ms={:.2} \
             present_ms={:.2} residency_ms={:.2} \
             vram_peak_mb={} vram_budget_min_mb={} shared_gpu_mem_mb={} \
             fg_backend={} fg_mult={} fg_reserve_mb={} fg_memory_overhead_mb={} \
             ram_free_min_mb={} commit_free_min_mb={} pressure_max={} raises={} recoveries={} \
             dropped_samples={} pulse_overhead_us={} applied_actions={} \
             window_id={} window_samples={} window_start_frame={} window_end_frame={} window_mode={} warmup={} \
             gpu_exec_ms={} compute_exec_ms={} gpu_exec_dropped_spans={} \
             gpu_exec_mode={} gpu_exec_alignment={} gpu_exec_incomplete={} \
             gpu_exec_span_count={} gpu_exec_contention_drops={} \
             gpu_exec_min_frame={} gpu_exec_max_frame={} \
             process_working_set_mb={} process_commit_mb={} \
             mean_ms={:.2} low_1pct_fps={} low_01pct_fps={} prep_ms={:.2} pso_wait_ms={:.2} \
             spike_cause={} gpu_exec_coverage_pct={} frame_pacing_mode={} frame_pacing_effective={} \
             gpu_exec_overflow_drops={} gpu_exec_skipped_lists={} \
             adapter_vram_used_mb={} adapter_vram_budget_mb={} adapter_vram_dedicated_mb={} \
             xefg_presents={} xefg_untagged={} xefg_pauses={} xefg_failed={} \
             xefg_sleep_ms={} xefg_sleep_max_ms={} xefg_last_result={} xefg_last_enabled={} \
             phase={} title_pool_used_mb={} title_pool_budget_mb={} gpu_exec_out_of_window_spans={} \
             presented_fps={} xefg_invalid_status={} xefg_shown_valid_presents={} \
             stream_read_avg_ms={} stream_q_oldest_ms={} stream_late_resources={} stream_missing_resources={} \
             flow_deadline_ms={} flow_spike_active={} flow_owner={} xefg_telemetry_drops={} \
             telemetry_active={} policy_mode={} build_fingerprint={} session_id={} settings_ack={} settings_ack_seq={}",
            self.schema_version,
            self.controller_mode.as_str(),
            self.frames,
            self.native_fps,
            gen_fps,
            disp_fps,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms,
            self.jitter_ms,
            self.stalls_50,
            self.stalls_100,
            self.stalls_250,
            self.thin_inline_ms,
            self.thin_sleep_ms,
            self.thin_close_ms,
            self.gpu_wait_ms,
            self.present_ms,
            self.residency_ms,
            fmt_opt_u32(self.vram_peak_mb),
            fmt_opt_u32(self.vram_budget_min_mb),
            fmt_opt_u32(self.shared_gpu_mem_mb),
            self.fg_backend,
            self.fg_effective_multiplier,
            fmt_opt_u32(self.fg_reserve_mb),
            fmt_opt_u32(self.fg_memory_overhead_mb),
            fmt_opt_u32(self.ram_free_min_mb),
            fmt_opt_u32(self.commit_free_min_mb),
            self.pressure_max,
            self.raises,
            self.recoveries,
            self.dropped_samples,
            self.pulse_overhead_us,
            actions,
            self.window_id,
            self.window_samples,
            self.window_start_frame,
            self.window_end_frame,
            window_mode,
            self.warmup,
            fmt_opt_f64_2(self.gpu_exec_ms),
            fmt_opt_f64_2(self.compute_exec_ms),
            self.gpu_exec_dropped_spans,
            gpu_mode,
            gpu_align,
            self.gpu_exec_incomplete,
            self.gpu_exec_span_count,
            self.gpu_exec_contention_drops,
            fmt_opt_u64(self.gpu_exec_min_frame),
            fmt_opt_u64(self.gpu_exec_max_frame),
            fmt_opt_u32(self.process_working_set_mb),
            fmt_opt_u32(self.process_commit_mb),
            self.mean_ms,
            low1,
            low01,
            self.prep_ms,
            self.pso_wait_ms,
            spike_cause,
            cov,
            fp_mode,
            fp_eff,
            self.gpu_exec_overflow_drops,
            self.gpu_exec_skipped_lists,
            fmt_opt_u32(self.adapter_vram_used_mb),
            fmt_opt_u32(self.adapter_vram_budget_mb),
            fmt_opt_u32(self.adapter_vram_dedicated_mb),
            fmt_opt_u64(self.xefg_presents),
            fmt_opt_u64(self.xefg_untagged),
            fmt_opt_u64(self.xefg_pauses),
            fmt_opt_u64(self.xefg_failed),
            fmt_opt_f64_2(self.xefg_sleep_ms),
            fmt_opt_f64_2(self.xefg_sleep_max_ms),
            fmt_opt_i32(self.xefg_last_result),
            fmt_opt_bool(self.xefg_last_enabled),
            phase,
            fmt_opt_u32(self.title_pool_used_mb),
            fmt_opt_u32(self.title_pool_budget_mb),
            self.gpu_exec_out_of_window_spans,
            disp_fps,
            fmt_opt_u64(self.xefg_invalid_status),
            fmt_opt_u64(self.xefg_shown_valid_presents),
            fmt_opt_f64_2(self.stream_read_avg_ms),
            fmt_opt_u64(self.stream_q_oldest_ms),
            fmt_opt_u64(self.stream_late_resources),
            fmt_opt_u64(self.stream_missing_resources),
            fmt_opt_f64_2(self.flow_deadline_ms),
            fmt_opt_bool(self.flow_spike_active),
            flow_owner,
            fmt_opt_u64(self.xefg_telemetry_drops),
            self.telemetry_active,
            if self.policy_mode.is_empty() { "off" } else { self.policy_mode },
            if self.build_fingerprint.is_empty() { "unknown" } else { self.build_fingerprint },
            if self.session_id.is_empty() { "unknown" } else { self.session_id },
            if self.settings_ack.is_empty() {
                "none".to_owned()
            } else {
                self.settings_ack
                    .iter()
                    .map(|(k, v)| format!("{k}:{v}"))
                    .collect::<Vec<_>>()
                    .join(",")
            },
            self.settings_ack_seq,
        )
    }

    /// Emits a deterministic JSON document without external crate dependencies.
    pub fn to_json(&self) -> String {
        let window_mode = if self.window_mode.is_empty() { "unknown" } else { self.window_mode };
        let phase = if self.phase.is_empty() { "unknown" } else { self.phase };
        let flow_owner = if self.flow_owner.is_empty() { "unknown" } else { self.flow_owner };
        let gpu_mode = if self.gpu_exec_mode.is_empty() { "disabled" } else { self.gpu_exec_mode };
        let gpu_align = if self.gpu_exec_alignment.is_empty() { "none" } else { self.gpu_exec_alignment };
        let spike_cause = if self.dominant_spike_cause.is_empty() { "unknown" } else { self.dominant_spike_cause };
        let fp_mode = if self.frame_pacing_mode.is_empty() { "default" } else { self.frame_pacing_mode };
        let fp_eff = if self.frame_pacing_effective.is_empty() { "baseline" } else { self.frame_pacing_effective };
        let policy_mode = if self.policy_mode.is_empty() { "off" } else { self.policy_mode };
        let build_fp = if self.build_fingerprint.is_empty() { "unknown" } else { self.build_fingerprint };
        let session_id = if self.session_id.is_empty() { "unknown" } else { self.session_id };
        let ack_json = self
            .settings_ack
            .iter()
            .map(|(k, v)| format!("\"{}\":\"{}\"", json_escape(k), json_escape(v)))
            .collect::<Vec<_>>()
            .join(",");
        let actions: Vec<String> = self
            .applied_actions
            .iter()
            .map(|a| format!("\"{}\"", json_escape(a)))
            .collect();
        format!(
            "{{\"schema_version\":{},\"controller_mode\":\"{}\",\"policy_mode\":\"{}\",\"telemetry_active\":{},\"build_fingerprint\":\"{}\",\"session_id\":\"{}\",\"phase\":\"{}\",\"frames\":{},\
             \"window_id\":{},\"window_samples\":{},\"window_start_frame\":{},\
             \"window_end_frame\":{},\"window_mode\":\"{}\",\"warmup\":{},\
             \"native_fps\":{:.2},\"generated_fps\":{},\"displayed_fps\":{},\"presented_fps\":{},\
             \"mean_ms\":{:.2},\"low_1pct_fps\":{},\"low_01pct_fps\":{},\
             \"p50_ms\":{:.2},\"p95_ms\":{:.2},\"p99_ms\":{:.2},\"max_ms\":{:.2},\"jitter_ms\":{:.2},\
             \"stalls_50\":{},\"stalls_100\":{},\"stalls_250\":{},\"dominant_spike_cause\":\"{}\",\
             \"thin_inline_ms\":{:.2},\"thin_sleep_ms\":{:.2},\"thin_close_ms\":{:.2},\
             \"prep_ms\":{:.2},\"pso_wait_ms\":{:.2},\
             \"gpu_exec_ms\":{},\"compute_exec_ms\":{},\"gpu_exec_dropped_spans\":{},\
             \"gpu_exec_mode\":\"{}\",\"gpu_exec_alignment\":\"{}\",\"gpu_exec_incomplete\":{},\
             \"gpu_exec_span_count\":{},\"gpu_exec_contention_drops\":{},\
             \"gpu_exec_overflow_drops\":{},\"gpu_exec_skipped_lists\":{},\"gpu_exec_out_of_window_spans\":{},\
             \"gpu_exec_coverage_pct\":{},\
             \"gpu_exec_min_frame\":{},\"gpu_exec_max_frame\":{},\
             \"gpu_wait_ms\":{:.2},\"present_ms\":{:.2},\"residency_ms\":{:.2},\
             \"vram_peak_mb\":{},\"vram_budget_min_mb\":{},\"shared_gpu_mem_mb\":{},\
             \"title_pool_used_mb\":{},\"title_pool_budget_mb\":{},\
             \"adapter_vram_used_mb\":{},\"adapter_vram_budget_mb\":{},\"adapter_vram_dedicated_mb\":{},\
             \"fg_backend\":\"{}\",\"fg_effective_multiplier\":{},\
             \"fg_reserve_mb\":{},\"fg_memory_overhead_mb\":{},\
             \"xefg_presents\":{},\"xefg_shown_valid_presents\":{},\"xefg_invalid_status\":{},\
             \"xefg_telemetry_drops\":{},\
             \"xefg_untagged\":{},\"xefg_pauses\":{},\"xefg_failed\":{},\
             \"xefg_sleep_ms\":{},\"xefg_sleep_max_ms\":{},\"xefg_last_result\":{},\"xefg_last_enabled\":{},\
             \"stream_read_avg_ms\":{},\"stream_q_oldest_ms\":{},\"stream_late_resources\":{},\"stream_missing_resources\":{},\
             \"flow_deadline_ms\":{},\"flow_spike_active\":{},\"flow_owner\":\"{}\",\
             \"ram_free_min_mb\":{},\"commit_free_min_mb\":{},\
             \"process_working_set_mb\":{},\"process_commit_mb\":{},\
             \"pressure_max\":{},\"raises\":{},\"recoveries\":{},\
             \"frame_pacing_mode\":\"{}\",\"frame_pacing_effective\":\"{}\",\
             \"dropped_samples\":{},\"pulse_overhead_us\":{},\"applied_actions\":[{}],\"settings_ack\":{{{}}},\"settings_ack_seq\":{}}}",
            self.schema_version,
            self.controller_mode.as_str(),
            json_escape(policy_mode),
            self.telemetry_active,
            json_escape(build_fp),
            json_escape(session_id),
            json_escape(phase),
            self.frames,
            self.window_id,
            self.window_samples,
            self.window_start_frame,
            self.window_end_frame,
            json_escape(window_mode),
            self.warmup,
            self.native_fps,
            json_opt_f64(self.generated_fps),
            json_opt_f64(self.displayed_fps),
            json_opt_f64(self.displayed_fps),
            self.mean_ms,
            json_opt_f64(self.low_1pct_fps),
            json_opt_f64(self.low_01pct_fps),
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms,
            self.jitter_ms,
            self.stalls_50,
            self.stalls_100,
            self.stalls_250,
            json_escape(spike_cause),
            self.thin_inline_ms,
            self.thin_sleep_ms,
            self.thin_close_ms,
            self.prep_ms,
            self.pso_wait_ms,
            json_opt_f64(self.gpu_exec_ms),
            json_opt_f64(self.compute_exec_ms),
            self.gpu_exec_dropped_spans,
            json_escape(gpu_mode),
            json_escape(gpu_align),
            self.gpu_exec_incomplete,
            self.gpu_exec_span_count,
            self.gpu_exec_contention_drops,
            self.gpu_exec_overflow_drops,
            self.gpu_exec_skipped_lists,
            self.gpu_exec_out_of_window_spans,
            json_opt_f64(self.gpu_exec_coverage_pct),
            json_opt_u64(self.gpu_exec_min_frame),
            json_opt_u64(self.gpu_exec_max_frame),
            self.gpu_wait_ms,
            self.present_ms,
            self.residency_ms,
            json_opt_u32(self.vram_peak_mb),
            json_opt_u32(self.vram_budget_min_mb),
            json_opt_u32(self.shared_gpu_mem_mb),
            json_opt_u32(self.title_pool_used_mb),
            json_opt_u32(self.title_pool_budget_mb),
            json_opt_u32(self.adapter_vram_used_mb),
            json_opt_u32(self.adapter_vram_budget_mb),
            json_opt_u32(self.adapter_vram_dedicated_mb),
            json_escape(self.fg_backend),
            self.fg_effective_multiplier,
            json_opt_u32(self.fg_reserve_mb),
            json_opt_u32(self.fg_memory_overhead_mb),
            json_opt_u64(self.xefg_presents),
            json_opt_u64(self.xefg_shown_valid_presents),
            json_opt_u64(self.xefg_invalid_status),
            json_opt_u64(self.xefg_telemetry_drops),
            json_opt_u64(self.xefg_untagged),
            json_opt_u64(self.xefg_pauses),
            json_opt_u64(self.xefg_failed),
            json_opt_f64(self.xefg_sleep_ms),
            json_opt_f64(self.xefg_sleep_max_ms),
            json_opt_i32(self.xefg_last_result),
            json_opt_bool(self.xefg_last_enabled),
            json_opt_f64(self.stream_read_avg_ms),
            json_opt_u64(self.stream_q_oldest_ms),
            json_opt_u64(self.stream_late_resources),
            json_opt_u64(self.stream_missing_resources),
            json_opt_f64(self.flow_deadline_ms),
            json_opt_bool(self.flow_spike_active),
            json_escape(flow_owner),
            json_opt_u32(self.ram_free_min_mb),
            json_opt_u32(self.commit_free_min_mb),
            json_opt_u32(self.process_working_set_mb),
            json_opt_u32(self.process_commit_mb),
            self.pressure_max,
            self.raises,
            self.recoveries,
            json_escape(fp_mode),
            json_escape(fp_eff),
            self.dropped_samples,
            self.pulse_overhead_us,
            actions.join(","),
            ack_json,
            self.settings_ack_seq,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_mode_defaults_off_and_parses_observe_experimental() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("auto")] {
            assert_eq!(ControllerMode::parse(off), ControllerMode::Off);
        }
        assert_eq!(ControllerMode::parse(Some("observe")), ControllerMode::Observe);
        assert_eq!(ControllerMode::parse(Some("EXPERIMENTAL")), ControllerMode::Experimental);
    }

    #[test]
    fn snapshot_preserves_fk_keys_and_never_fabricates_unknown_values() {
        let s = TelemetrySnapshotV1 {
            schema_version: TELEMETRY_SCHEMA_VERSION,
            controller_mode: ControllerMode::Observe,
            frames: 300,
            window_id: 2,
            window_samples: 300,
            window_start_frame: 301,
            window_end_frame: 600,
            window_mode: "disjoint",
            warmup: false,
            native_fps: 20.0,
            generated_fps: Some(20.0),
            displayed_fps: Some(40.0),
            gpu_exec_ms: Some(22.5),
            compute_exec_ms: None,
            gpu_exec_mode: "list_span_approx",
            gpu_exec_alignment: "landed_window",
            gpu_exec_incomplete: true,
            gpu_exec_span_count: 142,
            gpu_exec_contention_drops: 2,
            gpu_exec_dropped_spans: 3,
            gpu_exec_min_frame: Some(299),
            gpu_exec_max_frame: Some(600),
            fg_backend: "dlss",
            fg_effective_multiplier: 2,
            fg_reserve_mb: Some(180),
            fg_memory_overhead_mb: None,
            ram_free_min_mb: None,
            commit_free_min_mb: None,
            process_working_set_mb: Some(0),
            process_commit_mb: None,
            applied_actions: vec!["observe_only".into()],
            mean_ms: 50.0,
            low_1pct_fps: Some(14.5),
            low_01pct_fps: Some(10.2),
            prep_ms: 3.25,
            pso_wait_ms: 0.50,
            dominant_spike_cause: "present",
            gpu_exec_coverage_pct: Some(100.0),
            frame_pacing_mode: "adaptive",
            frame_pacing_effective: "adaptive_hold_yielded",
            telemetry_active: true,
            policy_mode: "observe",
            build_fingerprint: "abc1234",
            session_id: "sess-42-1000",
            settings_ack: vec![("frame_pacing".into(), "1@written".into()), ("stream_policy".into(), "deadline@applied".into())],
            settings_ack_seq: 7,
            ..TelemetrySnapshotV1::default()
        };
        let line = s.to_log_line();
        for required in [
            "schema_version=1",
            "controller_mode=observe",
            "telemetry_active=true",
            "policy_mode=observe",
            "build_fingerprint=abc1234",
            "session_id=sess-42-1000",
            "settings_ack=frame_pacing:1@written,stream_policy:deadline@applied",
            "settings_ack_seq=7",
            "real_fps=20.0",
            "generated_fps=20.0",
            "displayed_fps=40.0",
            "fg_memory_overhead_mb=unknown",
            "ram_free_min_mb=unknown",
            "commit_free_min_mb=unknown",
            "applied_actions=observe_only",
            "window_id=2",
            "window_samples=300",
            "window_start_frame=301",
            "window_end_frame=600",
            "window_mode=disjoint",
            "warmup=false",
            "gpu_exec_ms=22.50",
            "compute_exec_ms=unknown",
            "gpu_exec_mode=list_span_approx",
            "gpu_exec_alignment=landed_window",
            "gpu_exec_incomplete=true",
            "gpu_exec_span_count=142",
            "gpu_exec_contention_drops=2",
            "gpu_exec_dropped_spans=3",
            "gpu_exec_min_frame=299",
            "gpu_exec_max_frame=600",
            "process_working_set_mb=0",
            "process_commit_mb=unknown",
            "mean_ms=50.00",
            "low_1pct_fps=14.5",
            "low_01pct_fps=10.2",
            "prep_ms=3.25",
            "pso_wait_ms=0.50",
            "spike_cause=present",
            "gpu_exec_coverage_pct=100.0",
            "frame_pacing_mode=adaptive",
            "frame_pacing_effective=adaptive_hold_yielded",
        ] {
            assert!(line.contains(required), "missing {required} in {line}");
        }
        let json = s.to_json();
        assert!(json.contains("\"schema_version\":1"));
        assert!(json.contains("\"mean_ms\":50.00"));
        assert!(json.contains("\"low_1pct_fps\":14.50"));
        assert!(json.contains("\"low_01pct_fps\":10.20"));
        assert!(json.contains("\"prep_ms\":3.25"));
        assert!(json.contains("\"pso_wait_ms\":0.50"));
        assert!(json.contains("\"dominant_spike_cause\":\"present\""));
        assert!(json.contains("\"gpu_exec_coverage_pct\":100.00"));
        assert!(json.contains("\"frame_pacing_mode\":\"adaptive\""));
        assert!(json.contains("\"frame_pacing_effective\":\"adaptive_hold_yielded\""));
        assert!(json.contains("\"window_id\":2"));
        assert!(json.contains("\"window_mode\":\"disjoint\""));
        assert!(json.contains("\"warmup\":false"));
        assert!(json.contains("\"gpu_exec_ms\":22.50"));
        assert!(json.contains("\"compute_exec_ms\":null"));
        assert!(json.contains("\"gpu_exec_mode\":\"list_span_approx\""));
        assert!(json.contains("\"gpu_exec_alignment\":\"landed_window\""));
        assert!(json.contains("\"gpu_exec_incomplete\":true"));
        assert!(json.contains("\"gpu_exec_span_count\":142"));
        assert!(json.contains("\"gpu_exec_contention_drops\":2"));
        assert!(json.contains("\"gpu_exec_dropped_spans\":3"));
        assert!(json.contains("\"gpu_exec_min_frame\":299"));
        assert!(json.contains("\"gpu_exec_max_frame\":600"));
        assert!(json.contains("\"fg_memory_overhead_mb\":null"));
        assert!(json.contains("\"ram_free_min_mb\":null"));
        assert!(json.contains("\"process_working_set_mb\":0"));
        assert!(json.contains("\"process_commit_mb\":null"));
        assert!(json.contains("\"applied_actions\":[\"observe_only\"]"));
        assert!(json.contains("\"settings_ack\":{\"frame_pacing\":\"1@written\",\"stream_policy\":\"deadline@applied\"}"));
        assert!(json.contains("\"settings_ack_seq\":7"));
        assert!(line.contains("gpu_exec_overflow_drops=0"));
        assert!(line.contains("gpu_exec_skipped_lists=0"));
        assert!(line.contains("adapter_vram_used_mb=unknown"));
        assert!(line.contains("adapter_vram_budget_mb=unknown"));
        assert!(line.contains("adapter_vram_dedicated_mb=unknown"));
        assert!(line.contains("xefg_presents=unknown"));
        assert!(line.contains("xefg_last_result=unknown"));
        assert!(line.contains("xefg_last_enabled=unknown"));
        assert!(json.contains("\"gpu_exec_overflow_drops\":0"));
        assert!(json.contains("\"gpu_exec_skipped_lists\":0"));
        assert!(json.contains("\"adapter_vram_used_mb\":null"));
        assert!(json.contains("\"xefg_presents\":null"));
        assert!(json.contains("\"xefg_last_enabled\":null"));

        let s2 = TelemetrySnapshotV1 {
            gpu_exec_overflow_drops: 5,
            gpu_exec_skipped_lists: 7,
            adapter_vram_used_mb: Some(4912),
            adapter_vram_budget_mb: Some(5280),
            adapter_vram_dedicated_mb: Some(6001),
            xefg_presents: Some(300),
            xefg_untagged: Some(2),
            xefg_pauses: Some(1),
            xefg_failed: Some(0),
            xefg_sleep_ms: Some(4.25),
            xefg_sleep_max_ms: Some(11.5),
            xefg_last_result: Some(0),
            xefg_last_enabled: Some(true),
            ..s
        };
        let line2 = s2.to_log_line();
        assert!(line2.contains("gpu_exec_overflow_drops=5"));
        assert!(line2.contains("gpu_exec_skipped_lists=7"));
        assert!(line2.contains("adapter_vram_used_mb=4912"));
        assert!(line2.contains("adapter_vram_budget_mb=5280"));
        assert!(line2.contains("adapter_vram_dedicated_mb=6001"));
        assert!(line2.contains("xefg_presents=300"));
        assert!(line2.contains("xefg_sleep_ms=4.25"));
        assert!(line2.contains("xefg_sleep_max_ms=11.50"));
        assert!(line2.contains("xefg_last_result=0"));
        assert!(line2.contains("xefg_last_enabled=true"));
        let json2 = s2.to_json();
        assert!(json2.contains("\"adapter_vram_used_mb\":4912"));
        assert!(json2.contains("\"xefg_last_enabled\":true"));
        assert!(line2.contains("phase=unknown"));
        assert!(line2.contains("title_pool_used_mb=unknown"));
        assert!(line2.contains("gpu_exec_out_of_window_spans=0"));
        assert!(line2.contains("presented_fps=40.0"));
        assert!(line2.contains("xefg_invalid_status=unknown"));
        assert!(line2.contains("stream_read_avg_ms=unknown"));
        assert!(json2.contains("\"presented_fps\":40.00"));
        assert!(json2.contains("\"gpu_exec_out_of_window_spans\":0"));
        assert!(line2.contains("flow_deadline_ms=unknown"));
        assert!(line2.contains("flow_spike_active=unknown"));
        assert!(line2.contains("flow_owner=unknown"));
        assert!(line2.contains("xefg_telemetry_drops=unknown"));
        assert!(json2.contains("\"flow_deadline_ms\":null"));
        assert!(json2.contains("\"xefg_telemetry_drops\":null"));
    }
}
