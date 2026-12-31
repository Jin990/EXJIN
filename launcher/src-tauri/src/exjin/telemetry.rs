// SPDX-License-Identifier: GPL-3.0-or-later
//! EXJIN telemetry parser & diagnostics exporter (Antigravity_FK, v0.1.10).
//!
//! Synced directly with MK's latest runtime commit (`c9733fa`):
//! `crates/larp-gpu/src/exjin/telemetry.rs` + `pulse.rs` (`EXJIN_TELEMETRY=1`):
//!
//! `exjin-pulse: session telemetry summary
//!  summary=frames=300 real_fps=52.4 p50_ms=18.9 p95_ms=22.1 p99_ms=27.5
//!  max_ms=54.2 jitter_ms=1.1 stalls_50=1 stalls_100=0 stalls_250=0
//!  thin_inline_ms=1.40 thin_sleep_ms=0.30 thin_close_ms=0.60 gpu_wait_ms=9.20
//!  present_ms=0.90 residency_ms=0.10 vram_peak_mb=4920 vram_budget_min_mb=5120
//!  ram_free_min_mb=unknown commit_free_min_mb=unknown pressure_max=2 raises=3 recoveries=1`
//!
//! Guarantees:
//! - Strictly separates `nativeFps`, `generatedFps`, and `displayedFps`.
//! - Parses `commit_free_min_mb` and handles `unknown` as `None` (never `0`).
//! - Distinguishes measured FG overhead from estimated/reserved FG budget.
//! - Identifies telemetry format version (`exjin-pulse` v2 vs `exjin` v1) and stale sessions.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::Serialize;

const STALE_SESSION_SECS: u64 = 3600;
const MAX_LOG_TAIL_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryWindow {
    pub schema: &'static str,
    pub format_version: &'static str,
    pub frames: u64,
    /// Native rendered FPS (`real_fps` in MK's runtime log).
    pub native_fps: f64,
    /// Generated-only frame rate when explicitly reported by the runtime.
    pub generated_fps: Option<f64>,
    /// Final displayed frame rate (`native + generated`) when explicitly reported.
    pub displayed_fps: Option<f64>,
    /// Optional 1% / 0.1% low FPS when explicitly emitted by the runtime.
    pub low_1_fps: Option<f64>,
    pub low_0_1_fps: Option<f64>,
    /// Optional average real frame time (ms) when explicitly emitted by the runtime.
    pub avg_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub stalls_50: u64,
    pub stalls_100: u64,
    pub stalls_250: u64,
    pub thin_inline_ms: Option<f64>,
    pub thin_sleep_ms: Option<f64>,
    pub thin_close_ms: Option<f64>,
    /// Approximate graphics-queue command-list duration (ms/frame, merged non-overlapping), not a per-pass timer.
    pub gpu_exec_ms: Option<f64>,
    /// Approximate compute-queue command-list duration (ms/frame, merged non-overlapping), emitted by MK 2c726f8+.
    pub compute_exec_ms: Option<f64>,
    /// `"disabled"` or `"list_span_approx"` (MK 4fd5737+).
    pub gpu_exec_mode: Option<String>,
    /// `"none"` or `"landed_window"` — spans grouped by landing window, not submission frame (MK 4fd5737+).
    pub gpu_exec_alignment: Option<String>,
    /// Runtime flag indicating overflow, contention drops, failed drain lock, or stale-window discard (MK 4fd5737+).
    pub gpu_exec_incomplete: Option<bool>,
    /// Valid command-list timestamp spans collected across queues in this window (MK 4fd5737+).
    pub gpu_exec_span_count: Option<u64>,
    /// Timestamp spans dropped due to lock contention (MK 4fd5737+).
    pub gpu_exec_contention_drops: Option<u64>,
    /// GPU timestamp spans dropped due to cap overflow or contention in this window (MK 2c726f8+).
    pub gpu_exec_dropped_spans: Option<u64>,
    /// Lowest engine frame counter observed among landed spans in this window (MK 4fd5737+).
    pub gpu_exec_min_frame: Option<u64>,
    /// Highest engine frame counter observed among landed spans in this window (MK 4fd5737+).
    pub gpu_exec_max_frame: Option<u64>,
    /// True when runtime marks spans incomplete, spans/samples dropped, startup/warmup, or low sample count.
    pub timing_incomplete: bool,
    /// CPU time spent waiting on GPU fences (`gpu_wait_ms`).
    pub gpu_wait_ms: Option<f64>,
    /// Presentation wait duration (`present_ms`).
    pub present_ms: Option<f64>,
    pub residency_ms: Option<f64>,
    /// Legacy title/internal texture pool peak reading (NOT DXGI adapter-wide VRAM).
    pub vram_peak_mb: Option<u32>,
    /// Legacy title/internal texture pool budget minimum (NOT DXGI adapter-wide VRAM).
    pub vram_budget_min_mb: Option<u32>,
    // MK 8164eb6 true DXGI adapter-wide LOCAL VRAM usage, budget, and physical dedicated capacity.
    pub adapter_vram_used_mb: Option<u32>,
    pub adapter_vram_budget_mb: Option<u32>,
    pub adapter_vram_dedicated_mb: Option<u32>,
    /// Measured FG memory delta (actual), `None` unless emitted by runtime.
    pub fg_measured_overhead_mb: Option<u32>,
    /// Policy-reserved FG budget (estimated), separate from actual overhead.
    pub fg_reserved_budget_mb: Option<u32>,
    pub shared_gpu_mem_mb: Option<u32>,
    pub process_working_set_mb: Option<u32>,
    pub process_commit_mb: Option<u32>,
    pub ram_free_min_mb: Option<u32>,
    pub commit_free_min_mb: Option<u32>,
    pub pressure_max: u32,
    pub raises: u32,
    pub recoveries: u32,
    pub schema_version: Option<u32>,
    pub dropped_samples: Option<u64>,
    pub pulse_overhead_us: Option<u64>,
    pub fg_backend: Option<String>,
    pub fg_mult: Option<u32>,
    pub applied_actions: Vec<String>,
    // MK 8164eb6 GPU span overflow / skipped-list split (distinct from contention drops).
    pub gpu_exec_overflow_drops: Option<u64>,
    pub gpu_exec_skipped_lists: Option<u64>,
    // MK 8164eb6 XeSS FG PresentStatus raw measured counters (separate from derived generated/displayed FPS).
    pub xefg_presents: Option<u64>,
    pub xefg_untagged: Option<u64>,
    pub xefg_pauses: Option<u64>,
    pub xefg_failed: Option<u64>,
    pub xefg_sleep_ms: Option<f64>,
    pub xefg_sleep_max_ms: Option<f64>,
    pub xefg_last_result: Option<i32>,
    pub xefg_last_enabled: Option<bool>,
    // Session-cumulative runtime measurements (MK v0.1.11 / v0.1.12), not per-window estimates.
    pub demand_pso_stalls: Option<u64>,
    pub demand_pso_max_ms: Option<u64>,
    pub preload_ram_skipped: Option<u64>,
    pub preload_ram_recoveries: Option<u64>,
    pub storage_read_avg_ms: Option<f64>,
    pub storage_read_max_ms: Option<f64>,
    pub residency_count: Option<u64>,
    pub residency_avg_ms: Option<f64>,
    pub residency_max_ms: Option<f64>,
    pub late_resources: Option<u64>,
    pub missing_resources: Option<u64>,
    pub residency_churn: Option<u64>,
    pub storage_queue_waiting: Option<u64>,
    pub storage_queue_oldest_ms: Option<u64>,
    pub pending_texture_upgrades: Option<u64>,
    pub geometry_uploaded_mb: Option<f64>,
    // Reproducibility / explicit window identity & boundary metadata (MK 0519643+).
    pub window_index: usize,
    pub window_id: Option<String>,
    pub sample_count: u64,
    pub start_frame: Option<u64>,
    pub end_frame: Option<u64>,
    pub window_kind: &'static str,
    pub build_fingerprint: Option<String>,
    pub session_id: Option<String>,
    pub startup_likely: bool,
    pub low_sample_count: bool,
    /// True ONLY when explicit `window_id` or `(start_frame, end_frame)` boundaries duplicate a prior window.
    pub duplicate_window: bool,
    /// True when explicit `(start_frame, end_frame)` ranges overlap (even if metrics differ).
    pub overlapping_window: bool,
    /// Informational only: consecutive metrics match without explicit window identity (NOT proof of duplicate).
    pub repeated_metrics_only: bool,
    pub bottleneck: String,
    pub advisory_mode: Option<String>,
    // MK dea6b5e additive diagnostics & verified frame-pacing contract fields.
    pub prep_ms: Option<f64>,
    pub pso_wait_ms: Option<f64>,
    pub dominant_spike_cause: Option<String>,
    pub gpu_exec_coverage_pct: Option<f64>,
    pub frame_pacing_mode: Option<String>,
    pub frame_pacing_effective: Option<String>,
    // v0.1.14 additive separation: internally tracked pool allocations (never conflated with DXGI adapter VRAM)
    // and optional runtime event/phase tag (`settings_transition` | `loading` | `mixed` | `steady_gameplay` | `pause` | `menu` | `unknown`).
    pub internal_vram_mb: Option<u32>,
    pub window_phase: Option<String>,
    // MK 890ba02 final additive v0.1.14 contract fields (None when unknown/unobserved).
    pub phase: Option<String>,
    pub title_pool_used_mb: Option<u32>,
    pub title_pool_budget_mb: Option<u32>,
    pub gpu_exec_out_of_window_spans: Option<u64>,
    pub presented_fps: Option<f64>,
    pub xefg_invalid_status: Option<u64>,
    pub xefg_shown_valid_presents: Option<u64>,
    pub xefg_telemetry_drops: Option<u64>,
    pub stream_read_avg_ms: Option<f64>,
    pub stream_q_oldest_ms: Option<u64>,
    pub stream_late_resources: Option<u64>,
    pub stream_missing_resources: Option<u64>,
    pub flow_deadline_ms: Option<f64>,
    pub flow_spike_active: Option<bool>,
    pub flow_owner: Option<String>,
    // MK v0.1.15 (471c582..bb90bb6) independent authority, acks, and sequence ordering.
    pub telemetry_active: Option<bool>,
    pub policy_mode: Option<String>,
    pub settings_ack: BTreeMap<String, SettingAckEntry>,
    pub settings_ack_seq: Option<u64>,
    /// True when `settings_ack_seq` decreased relative to an earlier window in the same session.
    pub ack_out_of_order: bool,
}

pub const VALID_ACK_STATES: &[&str] = &[
    "received",
    "written",
    "applied",
    "effective",
    "pending_reset",
    "pending_restart",
    "unsupported",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingAckEntry {
    pub value: String,
    /// One of `received | written | applied | effective | pending_reset | pending_restart | unsupported | unknown`.
    pub state: String,
    pub raw: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTelemetrySnapshot {
    pub schema: &'static str,
    pub available: bool,
    pub telemetry_version: Option<String>,
    pub source_file: Option<String>,
    pub modified_epoch_secs: Option<u64>,
    pub age_seconds: Option<u64>,
    pub is_stale: bool,
    pub window_count: usize,
    pub reproducible_window_count: usize,
    pub flagged_window_count: usize,
    /// True when the runtime log reports a previously distrusted translation profile (MK 09fd44f deduplicates repeated warnings, never repairs distrust).
    pub translation_profile_distrusted: bool,
    pub translation_distrust_signature: Option<String>,
    // v0.1.15 active-session identity & ordered ack summary.
    pub telemetry_active: Option<bool>,
    pub policy_mode: Option<String>,
    pub active_build_fingerprint: Option<String>,
    pub active_session_id: Option<String>,
    pub latest_settings_ack: BTreeMap<String, SettingAckEntry>,
    pub latest_settings_ack_seq: Option<u64>,
    pub stale_session_windows_dropped: usize,
    pub out_of_order_ack_windows: usize,
    pub latest: Option<TelemetryWindow>,
    pub recent: Vec<TelemetryWindow>,
    pub note: String,
}

fn parse_kv(line: &str) -> BTreeMap<&str, &str> {
    let mut map = BTreeMap::new();
    // Strip optional structured tracing prefixes.
    for token in line.split_whitespace() {
        let token = token.trim_start_matches('"');
        let token = token
            .strip_prefix("summary=")
            .or_else(|| token.strip_prefix("telemetry="))
            .or_else(|| token.strip_prefix("streaming="))
            .unwrap_or(token);
        let clean = token.trim_matches(|c| matches!(c, '"' | ',' | ';'));
        if let Some((k, v)) = clean.split_once('=') {
            map.insert(k, v.trim_matches(|c| matches!(c, '"' | ',' | ';')));
        }
    }
    map
}

fn classify_bottleneck(w: &TelemetryWindow) -> String {
    let mean_ms = if w.native_fps > 0.0 { 1000.0 / w.native_fps } else { 0.0 };
    if mean_ms <= 0.0 {
        return "Unavailable".to_owned();
    }
    let has_breakdown = w.gpu_wait_ms.is_some()
        || w.gpu_exec_ms.is_some()
        || w.thin_inline_ms.is_some()
        || w.thin_sleep_ms.is_some()
        || w.present_ms.is_some()
        || w.residency_ms.is_some();

    if w.residency_ms.unwrap_or(0.0) / mean_ms >= 0.18 {
        "ResidencyStall".to_owned()
    } else if w.thin_inline_ms.unwrap_or(0.0) / mean_ms >= 0.25 && w.thin_sleep_ms.unwrap_or(0.0) / mean_ms >= 0.20 {
        "DeferredMixedBound".to_owned()
    } else if w.thin_inline_ms.unwrap_or(0.0) / mean_ms >= 0.28 {
        "DeferredInlineBound".to_owned()
    } else if w.thin_sleep_ms.unwrap_or(0.0) / mean_ms >= 0.28 {
        "DeferredSleepBound".to_owned()
    } else if w.gpu_wait_ms.unwrap_or(0.0) / mean_ms >= 0.35 {
        "GpuBound".to_owned()
    } else if w.present_ms.unwrap_or(0.0) / mean_ms >= 0.30 {
        "PresentBound".to_owned()
    } else if w.stalls_250 > 0 {
        "LongFrameUnattributed".to_owned()
    } else if !has_breakdown {
        "Unavailable".to_owned()
    } else {
        "Balanced".to_owned()
    }
}

/// Parses one MK `exjin-pulse` (v0.1.10–v0.1.12+) or legacy `exjin` telemetry line.
/// Missing or `unknown` fields always remain `None`, never fabricated zeroes.
/// Measured zero values (e.g. `shared_gpu_mem_mb=0`) are preserved as `Some(0)`.
pub fn parse_telemetry_line(line: &str) -> Option<TelemetryWindow> {
    if !line.contains("real_fps=") || !line.contains("frames=") {
        return None;
    }
    let kv = parse_kv(line);
    let is_missing = |v: &str| {
        v.eq_ignore_ascii_case("unknown") || v.eq_ignore_ascii_case("none") || v == "-"
    };
    let u64_opt = |k: &str| kv.get(k).and_then(|v| if is_missing(v) { None } else { v.parse::<u64>().ok() });
    let u32_opt = |k: &str| kv.get(k).and_then(|v| if is_missing(v) { None } else { v.parse::<u32>().ok() });
    let i32_opt = |k: &str| kv.get(k).and_then(|v| if is_missing(v) { None } else { v.parse::<i32>().ok() });
    let f64_opt = |k: &str| {
        kv.get(k).and_then(|v| {
            if is_missing(v) {
                None
            } else {
                v.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
            }
        })
    };
    let str_opt = |k: &str| {
        kv.get(k)
            .filter(|v| !is_missing(v) && !v.is_empty())
            .map(|s| (*s).to_owned())
    };
    let bool_opt = |k: &str| kv.get(k).map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let bool_opt_strict = |k: &str| {
        kv.get(k).and_then(|v| {
            if is_missing(v) {
                None
            } else {
                match v.to_ascii_lowercase().as_str() {
                    "1" | "true" | "yes" => Some(true),
                    "0" | "false" | "no" => Some(false),
                    _ => None,
                }
            }
        })
    };

    let frames = u64_opt("frames")?;
    let sample_count = u64_opt("window_samples")
        .or_else(|| u64_opt("sample_count"))
        .unwrap_or(frames);
    let native_fps = f64_opt("real_fps")?;
    let is_pulse_v2 = line.contains("exjin-pulse") || kv.contains_key("commit_free_min_mb");
    let format_version = if is_pulse_v2 { "exjin-pulse-v2" } else { "exjin-telemetry-v1" };
    let advisory_mode = kv.get("controller_mode").or_else(|| kv.get("mode")).map(|s| (*s).to_owned());
    let emitted_bottleneck = kv
        .get("bottleneck")
        .map(|s| s.trim_matches(|c| matches!(c, '?' | '"' | ',')).to_owned());

    let schema_version = u32_opt("schema_version");
    let dropped_samples = u64_opt("dropped_samples");
    let pulse_overhead_us = u64_opt("pulse_overhead_us");
    let fg_backend = kv
        .get("fg_backend")
        .filter(|v| !v.eq_ignore_ascii_case("unknown"))
        .map(|s| (*s).to_owned());
    let fg_mult = u32_opt("fg_mult");
    let applied_actions = kv
        .get("applied_actions")
        .filter(|v| !v.eq_ignore_ascii_case("none") && !v.is_empty())
        .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(ToOwned::to_owned).collect())
        .unwrap_or_default();

    let window_id = str_opt("window_id");
    let start_frame = u64_opt("window_start_frame")
        .or_else(|| u64_opt("start_frame"))
        .or_else(|| u64_opt("frame_start"));
    let end_frame = u64_opt("window_end_frame")
        .or_else(|| u64_opt("end_frame"))
        .or_else(|| u64_opt("frame_end"));
    let explicit_mode = kv.get("window_mode").or_else(|| kv.get("window_type")).map(|s| s.to_ascii_lowercase());
    let explicit_warmup = bool_opt("warmup").unwrap_or(false)
        || bool_opt("startup").unwrap_or(false)
        || matches!(explicit_mode.as_deref(), Some("startup" | "warmup"));
    let window_kind = match explicit_mode.as_deref() {
        Some("startup") => "startup",
        Some("warmup") => "warmup",
        Some("rolling") => "rolling",
        Some("disjoint") => "disjoint",
        Some("independent") => "independent",
        _ if explicit_warmup => "warmup",
        _ => "unverified-boundaries",
    };

    let mut window = TelemetryWindow {
        schema: "exjin.telemetry.v2",
        format_version,
        frames,
        native_fps,
        generated_fps: f64_opt("generated_fps"),
        displayed_fps: f64_opt("displayed_fps"),
        low_1_fps: f64_opt("low_1_fps").or_else(|| f64_opt("low_1pct_fps")).or_else(|| f64_opt("one_pct_low_fps")),
        low_0_1_fps: f64_opt("low_0_1_fps").or_else(|| f64_opt("low_01pct_fps")).or_else(|| f64_opt("point_one_pct_low_fps")),
        avg_ms: f64_opt("avg_ms").or_else(|| f64_opt("mean_ms")),
        p50_ms: f64_opt("p50_ms"),
        p95_ms: f64_opt("p95_ms"),
        p99_ms: f64_opt("p99_ms"),
        max_ms: f64_opt("max_ms"),
        jitter_ms: f64_opt("jitter_ms"),
        stalls_50: u64_opt("stalls_50").unwrap_or(0),
        stalls_100: u64_opt("stalls_100").unwrap_or(0),
        stalls_250: u64_opt("stalls_250").unwrap_or(0),
        thin_inline_ms: f64_opt("thin_inline_ms"),
        thin_sleep_ms: f64_opt("thin_sleep_ms"),
        thin_close_ms: f64_opt("thin_close_ms"),
        gpu_exec_ms: f64_opt("gpu_exec_ms").or_else(|| f64_opt("gpu_time_ms")),
        compute_exec_ms: f64_opt("compute_exec_ms"),
        gpu_exec_mode: str_opt("gpu_exec_mode"),
        gpu_exec_alignment: str_opt("gpu_exec_alignment"),
        gpu_exec_incomplete: bool_opt("gpu_exec_incomplete"),
        gpu_exec_span_count: u64_opt("gpu_exec_span_count"),
        gpu_exec_contention_drops: u64_opt("gpu_exec_contention_drops"),
        gpu_exec_dropped_spans: u64_opt("gpu_exec_dropped_spans"),
        gpu_exec_min_frame: u64_opt("gpu_exec_min_frame"),
        gpu_exec_max_frame: u64_opt("gpu_exec_max_frame"),
        timing_incomplete: bool_opt("gpu_exec_incomplete").unwrap_or(false)
            || u64_opt("gpu_exec_contention_drops").unwrap_or(0) > 0
            || u64_opt("gpu_exec_overflow_drops").unwrap_or(0) > 0
            || u64_opt("gpu_exec_skipped_lists").unwrap_or(0) > 0
            || u64_opt("gpu_exec_out_of_window_spans").unwrap_or(0) > 0
            || u64_opt("gpu_exec_dropped_spans").unwrap_or(0) > 0
            || dropped_samples.unwrap_or(0) > 0
            || explicit_warmup
            || sample_count < 60,
        gpu_wait_ms: f64_opt("gpu_wait_ms"),
        present_ms: f64_opt("present_ms"),
        residency_ms: f64_opt("residency_ms"),
        vram_peak_mb: u32_opt("vram_peak_mb"),
        vram_budget_min_mb: u32_opt("vram_budget_min_mb"),
        adapter_vram_used_mb: u32_opt("adapter_vram_used_mb"),
        adapter_vram_budget_mb: u32_opt("adapter_vram_budget_mb"),
        adapter_vram_dedicated_mb: u32_opt("adapter_vram_dedicated_mb"),
        fg_measured_overhead_mb: u32_opt("fg_memory_overhead_mb").or_else(|| u32_opt("fg_overhead_mb")),
        fg_reserved_budget_mb: u32_opt("fg_reserve_mb"),
        shared_gpu_mem_mb: u32_opt("shared_gpu_mem_mb").or_else(|| u32_opt("shared_gpu_mb")),
        process_working_set_mb: u32_opt("process_working_set_mb").or_else(|| u32_opt("proc_ws_mb")),
        process_commit_mb: u32_opt("process_commit_mb").or_else(|| u32_opt("proc_commit_mb")),
        ram_free_min_mb: u32_opt("ram_free_min_mb"),
        commit_free_min_mb: u32_opt("commit_free_min_mb"),
        pressure_max: u32_opt("pressure_max").unwrap_or(0),
        raises: u32_opt("raises").unwrap_or(0),
        recoveries: u32_opt("recoveries").unwrap_or(0),
        schema_version,
        dropped_samples,
        pulse_overhead_us,
        fg_backend,
        fg_mult,
        applied_actions,
        gpu_exec_overflow_drops: u64_opt("gpu_exec_overflow_drops"),
        gpu_exec_skipped_lists: u64_opt("gpu_exec_skipped_lists"),
        xefg_presents: u64_opt("xefg_presents"),
        xefg_untagged: u64_opt("xefg_untagged"),
        xefg_pauses: u64_opt("xefg_pauses"),
        xefg_failed: u64_opt("xefg_failed"),
        xefg_sleep_ms: f64_opt("xefg_sleep_ms"),
        xefg_sleep_max_ms: f64_opt("xefg_sleep_max_ms"),
        xefg_last_result: i32_opt("xefg_last_result"),
        xefg_last_enabled: bool_opt_strict("xefg_last_enabled"),
        demand_pso_stalls: u64_opt("demand_pso_stalls"),
        demand_pso_max_ms: u64_opt("demand_pso_max_ms"),
        preload_ram_skipped: u64_opt("preload_ram_skipped"),
        preload_ram_recoveries: u64_opt("preload_ram_recoveries"),
        storage_read_avg_ms: f64_opt("read_avg_ms"),
        storage_read_max_ms: f64_opt("read_max_ms"),
        residency_count: u64_opt("residency_n"),
        residency_avg_ms: f64_opt("residency_avg_ms"),
        residency_max_ms: f64_opt("residency_max_ms"),
        late_resources: u64_opt("late_resources"),
        missing_resources: u64_opt("missing_resources"),
        residency_churn: u64_opt("residency_churn"),
        storage_queue_waiting: u64_opt("q_wait"),
        storage_queue_oldest_ms: u64_opt("q_oldest_ms"),
        pending_texture_upgrades: u64_opt("tex_pending"),
        geometry_uploaded_mb: f64_opt("geo_total_mb"),
        window_index: 0,
        window_id,
        sample_count,
        start_frame,
        end_frame,
        window_kind,
        build_fingerprint: str_opt("build_fingerprint").or_else(|| str_opt("build_id")),
        session_id: str_opt("session_id"),
        startup_likely: explicit_warmup,
        low_sample_count: sample_count < 60,
        duplicate_window: false,
        overlapping_window: false,
        repeated_metrics_only: false,
        bottleneck: String::new(),
        advisory_mode,
        prep_ms: f64_opt("prep_ms"),
        pso_wait_ms: f64_opt("pso_wait_ms"),
        dominant_spike_cause: str_opt("spike_cause").or_else(|| str_opt("dominant_spike_cause")),
        gpu_exec_coverage_pct: f64_opt("gpu_exec_coverage_pct"),
        frame_pacing_mode: str_opt("frame_pacing_mode"),
        frame_pacing_effective: str_opt("frame_pacing_effective"),
        internal_vram_mb: u32_opt("internal_vram_mb").or_else(|| u32_opt("pool_used_mb")),
        window_phase: str_opt("phase")
            .or_else(|| str_opt("window_phase"))
            .or_else(|| str_opt("event_tag")),
        phase: str_opt("phase")
            .or_else(|| str_opt("window_phase"))
            .or_else(|| str_opt("event_tag")),
        title_pool_used_mb: u32_opt("title_pool_used_mb"),
        title_pool_budget_mb: u32_opt("title_pool_budget_mb"),
        gpu_exec_out_of_window_spans: u64_opt("gpu_exec_out_of_window_spans"),
        presented_fps: f64_opt("presented_fps").or_else(|| f64_opt("displayed_fps")),
        xefg_invalid_status: u64_opt("xefg_invalid_status"),
        xefg_shown_valid_presents: u64_opt("xefg_shown_valid_presents"),
        xefg_telemetry_drops: u64_opt("xefg_telemetry_drops"),
        stream_read_avg_ms: f64_opt("stream_read_avg_ms"),
        stream_q_oldest_ms: u64_opt("stream_q_oldest_ms"),
        stream_late_resources: u64_opt("stream_late_resources"),
        stream_missing_resources: u64_opt("stream_missing_resources"),
        flow_deadline_ms: f64_opt("flow_deadline_ms"),
        flow_spike_active: bool_opt_strict("flow_spike_active"),
        flow_owner: str_opt("flow_owner"),
        telemetry_active: bool_opt_strict("telemetry_active"),
        policy_mode: str_opt("policy_mode"),
        settings_ack: kv
            .get("settings_ack")
            .map(|raw| parse_settings_ack(raw))
            .unwrap_or_default(),
        settings_ack_seq: u64_opt("settings_ack_seq"),
        ack_out_of_order: false,
    };
    window.bottleneck = emitted_bottleneck.unwrap_or_else(|| classify_bottleneck(&window));
    Some(window)
}

const MAX_PARSED_SETTINGS_ACKS: usize = 64;

/// Parses MK v0.1.15 `settings_ack=key:value@state,key2:value2@state2` tokens safely.
/// - Handles all 7 states: `received`, `written`, `applied`, `effective`,
///   `pending_reset`, `pending_restart`, `unsupported`.
/// - Unknown states are preserved honestly as `"unknown"` (never promoted to `applied`/`effective`).
/// - Malformed or empty pairs are ignored; bounded to `MAX_PARSED_SETTINGS_ACKS` entries.
pub fn parse_settings_ack(raw: &str) -> BTreeMap<String, SettingAckEntry> {
    let mut out = BTreeMap::new();
    let trimmed = raw.trim().trim_matches(|c| matches!(c, '"' | ','));
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("unknown")
    {
        return out;
    }
    for pair in trimmed.split(',') {
        if out.len() >= MAX_PARSED_SETTINGS_ACKS {
            break;
        }
        let pair = pair.trim();
        let Some((key, rest)) = pair.split_once(':') else { continue };
        let key = key.trim();
        if key.is_empty()
            || key.len() > 64
            || !key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            continue;
        }
        let rest = rest.trim();
        if rest.is_empty() {
            continue;
        }
        let (value_raw, state_raw) = match rest.rsplit_once('@') {
            Some((v, s)) => (v.trim(), s.trim().to_ascii_lowercase()),
            None => (rest, "unknown".to_owned()),
        };
        if value_raw.is_empty() {
            continue;
        }
        let value: String = value_raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .take(32)
            .collect();
        if value.is_empty() {
            continue;
        }
        let state = if VALID_ACK_STATES.contains(&state_raw.as_str()) {
            state_raw
        } else {
            "unknown".to_owned()
        };
        out.insert(
            key.to_owned(),
            SettingAckEntry {
                raw: format!("{value}@{state}"),
                value,
                state,
            },
        );
    }
    out
}

fn same_window_signature(a: &TelemetryWindow, b: &TelemetryWindow) -> bool {
    a.sample_count == b.sample_count
        && (a.native_fps - b.native_fps).abs() < 1e-6
        && a.p50_ms == b.p50_ms
        && a.p95_ms == b.p95_ms
        && a.p99_ms == b.p99_ms
        && a.max_ms == b.max_ms
}

fn parse_telemetry_log_with_stats(text: &str, limit: usize) -> (Vec<TelemetryWindow>, usize, usize) {
    let mut windows: Vec<TelemetryWindow> = Vec::new();
    let mut seen_ids = std::collections::BTreeSet::new();
    let mut active_session_id: Option<String> = None;
    let mut max_ack_seq: Option<u64> = None;
    let mut stale_session_dropped = 0usize;
    let mut out_of_order_acks = 0usize;

    for line in text.lines() {
        // Window IDs and ack sequences restart per runtime hub; discard prior session state.
        if line.contains("exjin-pulse: async runtime hub started") {
            stale_session_dropped += windows.len();
            windows.clear();
            seen_ids.clear();
            active_session_id = None;
            max_ack_seq = None;
            continue;
        }
        let Some(mut w) = parse_telemetry_line(line) else { continue; };

        // Reject prior-session windows when a newer distinct `session_id` starts.
        if let Some(sid) = w.session_id.as_deref() {
            match active_session_id.as_deref() {
                Some(cur) if cur != sid => {
                    stale_session_dropped += windows.len();
                    windows.clear();
                    seen_ids.clear();
                    max_ack_seq = None;
                    active_session_id = Some(sid.to_owned());
                }
                None => {
                    active_session_id = Some(sid.to_owned());
                }
                _ => {}
            }
        }

        // Detect out-of-order monotonic `settings_ack_seq` within the active session.
        if let Some(seq) = w.settings_ack_seq {
            if let Some(prev_max) = max_ack_seq {
                if seq < prev_max {
                    w.ack_out_of_order = true;
                    out_of_order_acks += 1;
                } else {
                    max_ack_seq = Some(seq);
                }
            } else {
                max_ack_seq = Some(seq);
            }
        }

        w.window_index = windows.len() + 1;
        if !w.startup_likely && w.window_index == 1 {
            w.startup_likely = w.low_sample_count
                || w.demand_pso_stalls.unwrap_or(0) > 0
                || w.residency_ms.unwrap_or(0.0) > 5.0
                || w.stalls_250 > 0;
        }
        if w.startup_likely {
            w.timing_incomplete = true;
        }
        if let Some(id) = w.window_id.clone() {
            if !seen_ids.insert(id) {
                w.duplicate_window = true;
                w.window_kind = "duplicate";
            }
        }
        if let Some(prev) = windows.last() {
            let has_bounds = w.start_frame.is_some()
                && w.end_frame.is_some()
                && prev.start_frame.is_some()
                && prev.end_frame.is_some();
            if has_bounds {
                let (ps, pe) = (prev.start_frame.unwrap(), prev.end_frame.unwrap());
                let (cs, ce) = (w.start_frame.unwrap(), w.end_frame.unwrap());
                if ps == cs && pe == ce {
                    w.duplicate_window = true;
                    w.window_kind = "duplicate";
                } else if cs <= pe && ce >= ps {
                    w.overlapping_window = true;
                    if w.window_kind == "unverified-boundaries" {
                        w.window_kind = "overlapping";
                    }
                } else if w.window_kind == "unverified-boundaries" {
                    w.window_kind = "independent";
                }
            } else if w.window_id.is_none() && same_window_signature(prev, &w) {
                // Never treat identical metrics alone as proof of a duplicate window.
                w.repeated_metrics_only = true;
            }
        } else if w.window_kind == "unverified-boundaries" && w.start_frame.is_some() && w.end_frame.is_some() {
            w.window_kind = "independent";
        }
        if w.startup_likely && w.window_kind == "unverified-boundaries" {
            w.window_kind = "startup";
        }
        windows.push(w);
    }
    if windows.len() > limit {
        windows.drain(0..windows.len() - limit);
    }
    (windows, stale_session_dropped, out_of_order_acks)
}

/// Scans a log text buffer for MK telemetry windows, resetting identity tracking on
/// runtime hub restarts or `session_id` transitions and distinguishing confirmed duplicates,
/// overlapping ranges, rolling windows, startup/warmup windows, and out-of-order ack sequences.
pub fn parse_telemetry_log(text: &str, limit: usize) -> Vec<TelemetryWindow> {
    parse_telemetry_log_with_stats(text, limit).0
}

fn detect_translation_distrust(text: &str) -> (bool, Option<String>) {
    for line in text.lines() {
        if line.contains("shader cache: previously distrusted translation profile") {
            let sig = line
                .split_whitespace()
                .find_map(|tok| tok.strip_prefix("signature="))
                .map(|s| s.trim_matches(|c| matches!(c, '"' | ',' | ';')).to_owned());
            return (true, sig);
        }
    }
    (false, None)
}

// Read at most the requested tail plus one preceding byte. If the snapshot
// begins mid-line, discard only that partial record. A concurrent shrink may
// yield an empty tail; a concurrent append cannot exceed the byte ceiling.
fn read_bounded_tail(
    reader: &mut (impl Read + Seek),
    len: u64,
    limit: usize,
) -> io::Result<String> {
    let start = len.saturating_sub(limit as u64);
    let preceding = if start != 0 { 1usize } else { 0 };
    reader.seek(SeekFrom::Start(start.saturating_sub(preceding as u64)))?;
    let mut bytes = Vec::new();
    reader
        .take((limit + preceding) as u64)
        .read_to_end(&mut bytes)?;
    let offset = if preceding == 0 || bytes.is_empty() {
        0
    } else if bytes[0] == b'\n' {
        1
    } else {
        bytes.iter().position(|&c| c == b'\n').map_or(bytes.len(), |i| i + 1)
    };
    Ok(String::from_utf8_lossy(&bytes[offset..]).into_owned())
}

/// Reads the most recent telemetry log from `log_dir` with staleness metadata.
pub fn read_latest_from_dir(log_dir: &Path) -> SessionTelemetrySnapshot {
    let mut newest: Option<(SystemTime, std::path::PathBuf)> = None;
    if let Ok(entries) = fs::read_dir(log_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext_ok = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                e.eq_ignore_ascii_case("log") || e.eq_ignore_ascii_case("txt")
            });
            if !ext_ok {
                continue;
            }
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if super::cache::is_link(&meta) {
                    continue;
                }
                let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
                if newest.as_ref().is_none_or(|(t, _)| mtime > *t) {
                    newest = Some((mtime, path));
                }
            }
        }
    }

    let Some((mtime, path)) = newest else {
        return SessionTelemetrySnapshot {
            schema: "exjin.telemetry.v2",
            available: false,
            telemetry_version: None,
            source_file: None,
            modified_epoch_secs: None,
            age_seconds: None,
            is_stale: false,
            window_count: 0,
            reproducible_window_count: 0,
            flagged_window_count: 0,
            translation_profile_distrusted: false,
            translation_distrust_signature: None,
            telemetry_active: None,
            policy_mode: None,
            active_build_fingerprint: None,
            active_session_id: None,
            latest_settings_ack: BTreeMap::new(),
            latest_settings_ack_seq: None,
            stale_session_windows_dropped: 0,
            out_of_order_ack_windows: 0,
            latest: None,
            recent: Vec::new(),
            note: "No runtime log found yet. Enable EXJIN_TELEMETRY=1 (opt-in) to capture EXJIN Pulse summaries.".to_owned(),
        };
    };

    let modified_epoch_secs = mtime.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
    let age_seconds = SystemTime::now().duration_since(mtime).ok().map(|d| d.as_secs());
    let is_stale = age_seconds.is_some_and(|a| a > STALE_SESSION_SECS);

    let text = (|| -> io::Result<String> {
        let mut file = fs::File::open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Ok(String::new());
        }
        read_bounded_tail(&mut file, metadata.len(), MAX_LOG_TAIL_BYTES)
    })()
    .unwrap_or_default();

    let (translation_profile_distrusted, translation_distrust_signature) = detect_translation_distrust(&text);
    let (windows, stale_session_windows_dropped, out_of_order_ack_windows) = parse_telemetry_log_with_stats(&text, 24);
    let source_file = path.file_name().and_then(|n| n.to_str()).map(ToOwned::to_owned);
    if windows.is_empty() {
        return SessionTelemetrySnapshot {
            schema: "exjin.telemetry.v2",
            available: false,
            telemetry_version: None,
            source_file,
            modified_epoch_secs,
            age_seconds,
            is_stale,
            window_count: 0,
            reproducible_window_count: 0,
            flagged_window_count: 0,
            translation_profile_distrusted,
            translation_distrust_signature,
            telemetry_active: None,
            policy_mode: None,
            active_build_fingerprint: None,
            active_session_id: None,
            latest_settings_ack: BTreeMap::new(),
            latest_settings_ack_seq: None,
            stale_session_windows_dropped,
            out_of_order_ack_windows,
            latest: None,
            recent: Vec::new(),
            note: if translation_profile_distrusted {
                "Runtime log reports a previously distrusted translation profile (source-bound cache keys active; warning deduplication does NOT repair distrust).".to_owned()
            } else {
                "Runtime log present, but no EXJIN_TELEMETRY=1 summaries were emitted.".to_owned()
            },
        };
    }

    let flagged_window_count = windows
        .iter()
        .filter(|w| {
            w.startup_likely
                || w.low_sample_count
                || w.duplicate_window
                || w.overlapping_window
                || (w.window_kind != "disjoint" && w.window_kind != "independent")
        })
        .count();
    let reproducible_window_count = windows.len().saturating_sub(flagged_window_count);
    let latest = windows.last().cloned();
    let telemetry_version = latest.as_ref().map(|w| w.format_version.to_owned());

    // Pick highest in-order settings_ack snapshot from the active session, never fabricating
    // acks when the runtime explicitly reported `telemetry_active=false`.
    let latest_ack_win = if is_stale || latest.as_ref().and_then(|w| w.telemetry_active) == Some(false) {
        None
    } else {
        windows
            .iter()
            .filter(|w| !w.ack_out_of_order && w.telemetry_active != Some(false))
            // At the same sequence, an empty snapshot may be a legacy runtime
            // try-lock miss. Prefer a nonempty coherent snapshot, but never
            // fall back to an older sequence when a newer one exists.
            .max_by_key(|w| (w.settings_ack_seq.unwrap_or(0), !w.settings_ack.is_empty()))
    };
    let latest_settings_ack = latest_ack_win
        .map(|w| w.settings_ack.clone())
        .unwrap_or_default();
    let latest_settings_ack_seq = latest_ack_win.and_then(|w| w.settings_ack_seq);
    let telemetry_active = latest.as_ref().and_then(|w| w.telemetry_active);
    let policy_mode = latest.as_ref().and_then(|w| w.policy_mode.clone());
    let active_build_fingerprint = latest.as_ref().and_then(|w| w.build_fingerprint.clone());
    let active_session_id = latest.as_ref().and_then(|w| w.session_id.clone());

    let note = if is_stale {
        "Loaded previous session telemetry (stale: older than 1 hour).".to_owned()
    } else if telemetry_active == Some(false) {
        "Runtime reported telemetry_active=false; readback acknowledgments are withheld.".to_owned()
    } else if flagged_window_count > 0 {
        format!(
            "Loaded {} window(s): {} reproducible, {} flagged (startup/low-sample/duplicate/overlapping/unverified).",
            windows.len(),
            reproducible_window_count,
            flagged_window_count
        )
    } else {
        "Loaded measured windows emitted by EXJIN runtime telemetry.".to_owned()
    };

    SessionTelemetrySnapshot {
        schema: "exjin.telemetry.v2",
        available: true,
        telemetry_version,
        source_file,
        modified_epoch_secs,
        age_seconds,
        is_stale,
        window_count: windows.len(),
        reproducible_window_count,
        flagged_window_count,
        translation_profile_distrusted,
        translation_distrust_signature,
        telemetry_active,
        policy_mode,
        active_build_fingerprint,
        active_session_id,
        latest_settings_ack,
        latest_settings_ack_seq,
        stale_session_windows_dropped,
        out_of_order_ack_windows,
        latest,
        recent: windows,
        note,
    }
}

/// Redacts local user paths, email addresses, and common API tokens before export.
pub fn redact_text(input: &str) -> String {
    static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        [
            (r"(?i)[a-z]:\\Users\\[^\\\s]+", r"C:\Users\<USER>"),
            (r"/home/[^/\s]+", "/home/<USER>"),
            (r"/Users/[^/\s]+", "/Users/<USER>"),
            (r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b", "<REDACTED_TOKEN>"),
            (r"(?i)\bBearer\s+[A-Za-z0-9._\-]{16,}\b", "Bearer <REDACTED_TOKEN>"),
            (r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b", "<REDACTED_EMAIL>"),
        ].into_iter().map(|(p, replacement)| (Regex::new(p).expect("static redaction regex"), replacement)).collect()
    });
    let mut out = input.to_owned();
    for (re, rep) in PATTERNS.iter() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out
}

/// Redact values before serialization, so Windows backslashes and quotes never
/// introduce invalid JSON. Diagnostic exports need capacities, not local paths.
pub fn redact_diagnostics_json(input: &str) -> Result<String, String> {
    static PATH_VALUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:[a-z]:[\\/]|\\\\|(?:^|\s)/(?:[^/\s])|(?:^|\s)~/)")
            .expect("static path regex")
    });
    fn clean(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.retain(|key, _| {
                    let key = key.to_ascii_lowercase();
                    !matches!(
                        key.as_str(),
                        "path" | "sourcefile" | "source_file" | "game_path" | "cache_dir"
                            | "mods_dir" | "log_dir" | "username" | "user_name" | "hostname"
                            | "host_name" | "computername" | "computer_name" | "password"
                            | "token" | "access_token" | "auth_token" | "refresh_token"
                            | "session_token" | "secret" | "client_secret" | "authorization"
                            | "cookie" | "set-cookie" | "apikey" | "api_key" | "private_key"
                    )
                });
                for child in fields.values_mut() {
                    clean(child);
                }
            }
            serde_json::Value::Array(items) => {
                for child in items {
                    clean(child);
                }
            }
            serde_json::Value::String(s) => {
                if PATH_VALUE.is_match(s) {
                    *s = "<REDACTED_PATH>".to_owned();
                } else {
                    *s = redact_text(s);
                }
            }
            _ => {}
        }
    }
    let mut value: serde_json::Value =
        serde_json::from_str(input).map_err(|_| "Invalid diagnostic JSON".to_owned())?;
    if value.get("schema").and_then(serde_json::Value::as_str) != Some("exjin.diagnostics.v2") {
        return Err("Unsupported diagnostic JSON schema".to_owned());
    }
    clean(&mut value);
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn structured_diagnostics_remove_paths_and_preserve_measurements() {
        let input = serde_json::json!({
            "schema": "exjin.diagnostics.v2",
            "hardware": {
                "cacheStorage": {"path": r"D:\private folder\cache", "freeBytes": 4096},
                "gameStorage": {"path": r"\\server\share\private", "totalBytes": 8192}
            },
            "telemetry": {"sourceFile": "private-user.log", "nativeFps": 17.5, "note": r"reading E:\other\folder"},
            "settings": {"example": "/mnt/private/cache", "number": 25},
            "email": "someone@example.invalid",
            "api_key": "secret-value",
            "access_token": "tok-value",
            "game_path": "relative/private/folder",
            "private_key": "pem-value"
        });
        let encoded = redact_diagnostics_json(&input.to_string()).unwrap();
        let out: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(out["hardware"]["cacheStorage"]["freeBytes"], 4096);
        assert_eq!(out["hardware"]["gameStorage"]["totalBytes"], 8192);
        assert_eq!(out["telemetry"]["nativeFps"], 17.5);
        assert_eq!(out["settings"]["number"], 25);
        assert!(out["hardware"]["cacheStorage"].get("path").is_none());
        assert!(out["telemetry"].get("sourceFile").is_none());
        assert!(out.get("api_key").is_none());
        assert!(out.get("access_token").is_none());
        assert!(out.get("game_path").is_none());
        assert!(out.get("private_key").is_none());
        assert!(!encoded.contains("private"));
        assert!(!encoded.contains("secret-value"));
        assert!(!encoded.contains("tok-value"));
        assert!(!encoded.contains("example.invalid"));
        assert!(redact_diagnostics_json("{").is_err());
        assert!(redact_diagnostics_json(r#"{"schema":"other"}"#).is_err());
    }

    #[test]
    fn bounded_tail_keeps_short_file_and_exact_boundary() {
        let input = b"old\nnew\n";
        let len = input.len() as u64;
        assert_eq!(read_bounded_tail(&mut Cursor::new(input), len, 64).unwrap(), "old\nnew\n");
        assert_eq!(read_bounded_tail(&mut Cursor::new(input), len, 4).unwrap(), "new\n");
    }

    #[test]
    fn bounded_tail_discards_partial_record_and_respects_limit() {
        let input = b"discard-me\nvalid\n";
        let mut cursor = Cursor::new(input);
        let len = input.len() as u64;
        assert_eq!(read_bounded_tail(&mut cursor, len, 10).unwrap(), "valid\n");
        assert_eq!(cursor.position(), len);
        let mut grown = Cursor::new(b"first\nappended\n");
        let result = read_bounded_tail(&mut grown, 6, 6).unwrap();
        assert_eq!(result, "first\n");
        assert_eq!(grown.position(), 6);
    }

    #[test]
    fn bounded_tail_handles_truncation_and_no_complete_line() {
        assert_eq!(read_bounded_tail(&mut Cursor::new(b"x"), 500, 5).unwrap(), "");
        assert_eq!(read_bounded_tail(&mut Cursor::new(b"abcdefgh"), 8, 4).unwrap(), "");
    }

    #[test]
    fn parses_mk_c9733fa_pulse_line_with_unknown_and_commit_fields() {
        let line = "2026-12-29T16:00:00Z INFO exjin-pulse: telemetry and scheduling advisory mode=observe \
            summary=frames=300 real_fps=48.2 p50_ms=20.4 p95_ms=24.8 p99_ms=31.2 max_ms=58.0 jitter_ms=1.4 \
            stalls_50=1 stalls_100=0 stalls_250=0 thin_inline_ms=1.20 thin_sleep_ms=0.40 thin_close_ms=0.70 \
            gpu_wait_ms=8.90 present_ms=1.10 residency_ms=0.20 vram_peak_mb=4980 vram_budget_min_mb=5120 \
            ram_free_min_mb=unknown commit_free_min_mb=5800 pressure_max=2 raises=2 recoveries=1";
        let w = parse_telemetry_line(line).expect("should parse c9733fa exjin-pulse line");
        assert_eq!(w.format_version, "exjin-pulse-v2");
        assert_eq!(w.native_fps, 48.2);
        assert_eq!(w.generated_fps, None);
        assert_eq!(w.displayed_fps, None);
        assert_eq!(w.ram_free_min_mb, None);
        assert_eq!(w.commit_free_min_mb, Some(5800));
        assert_eq!(w.fg_measured_overhead_mb, None);
        assert_eq!(w.fg_reserved_budget_mb, None);
        assert_eq!(w.vram_peak_mb, Some(4980));
        assert_eq!(w.advisory_mode.as_deref(), Some("observe"));
    }

    #[test]
    fn parses_canonical_runtime_fields_without_inventing_measurements() {
        let line = "INFO exjin-pulse: session telemetry snapshot telemetry=\"schema_version=1 controller_mode=experimental frames=300 real_fps=20.0 generated_fps=unknown displayed_fps=unknown fg_memory_overhead_mb=unknown fg_reserve_mb=512 shared_gpu_mem_mb=64\"";
        let w = parse_telemetry_line(line).unwrap();
        assert_eq!(w.advisory_mode.as_deref(), Some("experimental"));
        assert_eq!(w.generated_fps, None);
        assert_eq!(w.displayed_fps, None);
        assert_eq!(w.fg_measured_overhead_mb, None);
        assert_eq!(w.fg_reserved_budget_mb, Some(512));
        assert_eq!(w.shared_gpu_mem_mb, Some(64));
        assert_eq!(w.bottleneck, "Unavailable");
    }

    #[test]
    fn separates_native_generated_displayed_and_measured_vs_reserved_fg() {
        let line = "exjin-pulse: frames=120 real_fps=50.0 generated_fps=50.0 displayed_fps=100.0 \
            fg_overhead_mb=420 fg_reserve_mb=640 commit_free_min_mb=unknown ram_free_min_mb=7200";
        let w = parse_telemetry_line(line).unwrap();
        assert_eq!(w.native_fps, 50.0);
        assert_eq!(w.generated_fps, Some(50.0));
        assert_eq!(w.displayed_fps, Some(100.0));
        assert_eq!(w.fg_measured_overhead_mb, Some(420));
        assert_eq!(w.fg_reserved_budget_mb, Some(640));
        assert_eq!(w.commit_free_min_mb, None);
        assert_eq!(w.ram_free_min_mb, Some(7200));
    }

    #[test]
    fn parses_mk_7b0e969_schema_v1_full_line() {
        let line = "INFO exjin-pulse: schema_version=1 controller_mode=observe frames=300 real_fps=45.5 \
            generated_fps=45.5 displayed_fps=91.0 p50_ms=21.8 p95_ms=26.4 p99_ms=32.1 max_ms=49.0 jitter_ms=1.2 \
            stalls_50=0 stalls_100=0 stalls_250=0 thin_inline_ms=1.30 thin_sleep_ms=0.25 thin_close_ms=0.55 \
            gpu_wait_ms=9.80 present_ms=0.85 residency_ms=0.15 vram_peak_mb=4920 vram_budget_min_mb=5120 \
            shared_gpu_mem_mb=128 fg_backend=dlss fg_mult=2 fg_reserve_mb=320 fg_memory_overhead_mb=unknown \
            ram_free_min_mb=8192 commit_free_min_mb=9216 pressure_max=1 raises=1 recoveries=1 \
            dropped_samples=3 pulse_overhead_us=42 applied_actions=observe_only,reserve_headroom";
        let w = parse_telemetry_line(line).expect("should parse MK 7b0e969 schema_version=1 line");
        assert_eq!(w.schema_version, Some(1));
        assert_eq!(w.advisory_mode.as_deref(), Some("observe"));
        assert_eq!(w.dropped_samples, Some(3));
        assert_eq!(w.pulse_overhead_us, Some(42));
        assert_eq!(w.fg_backend.as_deref(), Some("dlss"));
        assert_eq!(w.fg_mult, Some(2));
        assert_eq!(w.fg_reserved_budget_mb, Some(320));
        assert_eq!(w.fg_measured_overhead_mb, None);
        assert_eq!(w.shared_gpu_mem_mb, Some(128));
        assert_eq!(w.commit_free_min_mb, Some(9216));
        assert_eq!(w.applied_actions, vec!["observe_only", "reserve_headroom"]);
    }

    #[test]
    fn parses_mk_streaming_and_pso_fields_without_inventing_metrics() {
        let line = "INFO exjin-pulse: session telemetry snapshot demand_pso_stalls=1 demand_pso_max_ms=918 telemetry=\"schema_version=1 frames=300 real_fps=17.0 stalls_250=1\" streaming=\"read_n=2 read_avg_ms=4.25 read_max_ms=7.00 q_wait=0 q_oldest_ms=0 tex_pending=unknown geo_total_mb=32.50\"";
        let w = parse_telemetry_line(line).unwrap();
        assert_eq!(w.demand_pso_stalls, Some(1));
        assert_eq!(w.demand_pso_max_ms, Some(918));
        assert_eq!(w.storage_read_avg_ms, Some(4.25));
        assert_eq!(w.storage_read_max_ms, Some(7.0));
        assert_eq!(w.storage_queue_waiting, Some(0));
        assert_eq!(w.storage_queue_oldest_ms, Some(0));
        assert_eq!(w.pending_texture_upgrades, None);
        assert_eq!(w.geometry_uploaded_mb, Some(32.5));
        assert_eq!(w.bottleneck, "LongFrameUnattributed");
        let old = parse_telemetry_line("exjin-pulse: frames=30 real_fps=20").unwrap();
        assert_eq!(old.demand_pso_stalls, None);
        assert_eq!(old.storage_read_avg_ms, None);
        assert_eq!(old.geometry_uploaded_mb, None);
        assert_eq!(old.bottleneck, "Unavailable");
    }

    #[test]
    fn distinguishes_explicit_fg_off_from_unreported_backend() {
        let unknown = parse_telemetry_line("exjin-pulse: frames=30 real_fps=20 fg_backend=unknown").unwrap();
        assert_eq!(unknown.fg_backend, None);
        let off = parse_telemetry_line("exjin-pulse: frames=30 real_fps=20 fg_backend=none").unwrap();
        assert_eq!(off.fg_backend.as_deref(), Some("none"));
        let missing = parse_telemetry_line("exjin-pulse: frames=30 real_fps=20").unwrap();
        assert_eq!(missing.fg_backend, None);
    }

    #[test]
    fn parses_mk_v0112_streaming_ram_hysteresis_and_preserves_measured_zero() {
        let line = "INFO exjin-pulse: session telemetry snapshot demand_pso_stalls=2 demand_pso_max_ms=412 \
            preload_ram_skipped=5 preload_ram_recoveries=1 \
            telemetry=\"schema_version=1 controller_mode=observe frames=300 real_fps=41.2 p50_ms=23.5 p95_ms=unknown p99_ms=34.0 max_ms=52.0 \
            gpu_exec_ms=14.60 gpu_wait_ms=0.00 present_ms=0.00 shared_gpu_mem_mb=0 process_working_set_mb=6144 process_commit_mb=8200 ram_free_min_mb=4900 commit_free_min_mb=6100\" \
            streaming=\"read_n=4 read_avg_ms=2.10 read_max_ms=5.40 residency_n=3 residency_avg_ms=4.50 residency_max_ms=9.00 \
            late_resources=2 missing_resources=1 residency_churn=7 q_wait=1 q_oldest_ms=12 tex_pending=4 geo_total_mb=18.25\"";
        let w = parse_telemetry_line(line).expect("should parse MK v0.1.12 telemetry line");
        assert_eq!(w.p50_ms, Some(23.5));
        assert_eq!(w.p95_ms, None);
        assert_eq!(w.gpu_exec_ms, Some(14.6));
        assert_eq!(w.gpu_wait_ms, Some(0.0));
        assert_eq!(w.present_ms, Some(0.0));
        assert_eq!(w.shared_gpu_mem_mb, Some(0));
        assert_eq!(w.bottleneck, "Balanced");
        assert_eq!(w.process_working_set_mb, Some(6144));
        assert_eq!(w.process_commit_mb, Some(8200));
        assert_eq!(w.preload_ram_skipped, Some(5));
        assert_eq!(w.preload_ram_recoveries, Some(1));
        assert_eq!(w.residency_count, Some(3));
        assert_eq!(w.residency_avg_ms, Some(4.5));
        assert_eq!(w.residency_max_ms, Some(9.0));
        assert_eq!(w.late_resources, Some(2));
        assert_eq!(w.missing_resources, Some(1));
        assert_eq!(w.residency_churn, Some(7));

        let bare = parse_telemetry_line("exjin-pulse: frames=30 real_fps=18.0").unwrap();
        assert_eq!(bare.bottleneck, "Unavailable");
        assert_eq!(bare.shared_gpu_mem_mb, None);
        assert!(bare.low_sample_count);
    }

    #[test]
    fn distinguishes_repeated_metrics_from_explicit_duplicates_and_overlapping_rolling_windows() {
        // 1) Identical consecutive metrics WITHOUT explicit window_id or frame bounds -> NOT duplicate!
        let unverified = "\
exjin-pulse: frames=300 real_fps=45.0 p50_ms=22.0 p95_ms=26.0 p99_ms=31.0 max_ms=41.0
exjin-pulse: frames=300 real_fps=45.0 p50_ms=22.0 p95_ms=26.0 p99_ms=31.0 max_ms=41.0";
        let u = parse_telemetry_log(unverified, 10);
        assert!(!u[1].duplicate_window);
        assert!(!u[1].overlapping_window);
        assert!(u[1].repeated_metrics_only);
        assert_eq!(u[1].window_kind, "unverified-boundaries");

        // 2) Explicit rolling/overlapping frame bounds with DIFFERENT metrics -> overlapping!
        let rolling = "\
exjin-pulse: window_id=w1 start_frame=100 end_frame=399 window_mode=rolling frames=300 real_fps=44.0
exjin-pulse: window_id=w2 start_frame=250 end_frame=549 window_mode=rolling frames=300 real_fps=46.5
exjin-pulse: window_id=w2 start_frame=250 end_frame=549 window_mode=rolling frames=300 real_fps=46.5
exjin-pulse: window_id=w3 start_frame=550 end_frame=849 window_mode=independent frames=300 real_fps=47.0";
        let r = parse_telemetry_log(rolling, 10);
        assert_eq!(r[0].window_kind, "rolling");
        assert!(r[1].overlapping_window);
        assert!(!r[1].duplicate_window);
        assert!(r[2].duplicate_window);
        assert_eq!(r[2].window_kind, "duplicate");
        assert!(!r[3].overlapping_window);
        assert!(!r[3].duplicate_window);
        assert_eq!(r[3].window_kind, "independent");
    }

    #[test]
    fn parses_mk_0519643_disjoint_window_and_diagnostic_scenario() {
        let line = "INFO exjin-pulse: session telemetry snapshot telemetry=\"schema_version=1 controller_mode=experimental \
            frames=600 real_fps=16.6 generated_fps=unknown displayed_fps=unknown p50_ms=66.4 p95_ms=75.2 p99_ms=78.1 \
            gpu_exec_ms=unknown gpu_wait_ms=18.40 present_ms=21.27 residency_ms=1.10 \
            vram_peak_mb=4920 vram_budget_min_mb=5120 shared_gpu_mem_mb=1319 \
            fg_backend=none fg_mult=1 fg_reserve_mb=0 fg_memory_overhead_mb=unknown \
            ram_free_min_mb=376 commit_free_min_mb=2048 process_working_set_mb=6200 process_commit_mb=17512 \
            applied_actions=read_pool_trimmed window_id=2 window_samples=300 \
            window_start_frame=301 window_end_frame=600 window_mode=disjoint warmup=false \
            build_fingerprint=0519643 session_id=sess-20261230-a\"";
        let w = parse_telemetry_line(line).expect("should parse MK 0519643 disjoint line");
        assert_eq!(w.window_id.as_deref(), Some("2"));
        assert_eq!(w.sample_count, 300);
        assert_eq!(w.start_frame, Some(301));
        assert_eq!(w.end_frame, Some(600));
        assert_eq!(w.window_kind, "disjoint");
        assert!(!w.startup_likely);
        assert_eq!(w.native_fps, 16.6);
        assert_eq!(w.present_ms, Some(21.27));
        assert_eq!(w.shared_gpu_mem_mb, Some(1319));
        assert_eq!(w.ram_free_min_mb, Some(376));
        assert_eq!(w.process_commit_mb, Some(17512));
        assert_eq!(w.gpu_exec_ms, None);
        assert_eq!(w.fg_measured_overhead_mb, None);
        assert_eq!(w.applied_actions, vec!["read_pool_trimmed"]);
        assert_eq!(w.build_fingerprint.as_deref(), Some("0519643"));
        assert_eq!(w.session_id.as_deref(), Some("sess-20261230-a"));
    }

    #[test]
    fn parses_mk_4fd5737_gpu_span_timing_and_hub_reset() {
        let log = "\
INFO exjin-pulse: schema_version=1 frames=300 real_fps=40.0 window_id=1 window_samples=300 window_start_frame=1 window_end_frame=300 window_mode=disjoint warmup=false
INFO exjin-pulse: async runtime hub started
INFO exjin-pulse: schema_version=1 controller_mode=observe frames=300 real_fps=20.0 \
window_id=1 window_samples=300 window_start_frame=301 window_end_frame=600 window_mode=disjoint warmup=false \
gpu_exec_ms=22.50 compute_exec_ms=unknown gpu_exec_dropped_spans=3 \
gpu_exec_mode=list_span_approx gpu_exec_alignment=landed_window gpu_exec_incomplete=true \
gpu_exec_span_count=142 gpu_exec_contention_drops=2 gpu_exec_min_frame=299 gpu_exec_max_frame=600 \
build_fingerprint=4fd5737 session_id=sess-20261230-b";
        let windows = parse_telemetry_log(log, 10);
        // Hub restart clears prior session windows & seen_ids so new session's window_id=1 is NOT a duplicate.
        assert_eq!(windows.len(), 1);
        let w = &windows[0];
        assert!(!w.duplicate_window);
        assert_eq!(w.window_kind, "disjoint");
        assert_eq!(w.gpu_exec_ms, Some(22.5));
        assert_eq!(w.compute_exec_ms, None);
        assert_eq!(w.gpu_exec_mode.as_deref(), Some("list_span_approx"));
        assert_eq!(w.gpu_exec_alignment.as_deref(), Some("landed_window"));
        assert_eq!(w.gpu_exec_incomplete, Some(true));
        assert_eq!(w.gpu_exec_span_count, Some(142));
        assert_eq!(w.gpu_exec_contention_drops, Some(2));
        assert_eq!(w.gpu_exec_dropped_spans, Some(3));
        assert_eq!(w.gpu_exec_min_frame, Some(299));
        assert_eq!(w.gpu_exec_max_frame, Some(600));
        assert!(w.timing_incomplete);
        assert_eq!(w.build_fingerprint.as_deref(), Some("4fd5737"));
        assert_eq!(w.session_id.as_deref(), Some("sess-20261230-b"));
    }

    #[test]
    fn accepts_actual_mk_disjoint_schema_and_restarts_session_identity() {
        let log = "exjin-pulse: window_id=1 window_samples=300 window_start_frame=1 window_end_frame=300 window_mode=disjoint warmup=false frames=300 real_fps=20.0\n\
exjin-pulse: async runtime hub started\n\
exjin-pulse: window_id=1 window_samples=1200 window_start_frame=1 window_end_frame=1200 window_mode=disjoint warmup=false frames=1200 real_fps=25.0\n\
exjin-pulse: window_id=2 window_samples=1200 window_start_frame=1201 window_end_frame=2400 window_mode=disjoint warmup=false frames=1200 real_fps=20.0";
        let windows = parse_telemetry_log(log, 10);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].sample_count, 1200);
        assert_eq!(windows[0].start_frame, Some(1));
        assert_eq!(windows[0].end_frame, Some(1200));
        assert_eq!(windows[0].window_kind, "disjoint");
        assert!(!windows[0].duplicate_window);
        assert_eq!(windows[1].start_frame, Some(1201));
        assert_eq!(windows[1].end_frame, Some(2400));
        assert!(!windows[1].overlapping_window);
    }

    #[test]
    fn detects_translation_distrust_and_parses_optional_low_fps() {
        let log = "WARN shader cache: previously distrusted translation profile; using source-bound cache keys signature=deadbeef\n\
INFO exjin-pulse: frames=300 real_fps=45.0 avg_ms=22.2 low_1_fps=31.5 low_0_1_fps=24.0 window_mode=disjoint window_id=1 window_samples=300";
        let (distrusted, sig) = detect_translation_distrust(log);
        assert!(distrusted);
        assert_eq!(sig.as_deref(), Some("deadbeef"));
        let w = parse_telemetry_line(log.lines().nth(1).unwrap()).unwrap();
        assert_eq!(w.avg_ms, Some(22.2));
        assert_eq!(w.low_1_fps, Some(31.5));
        assert_eq!(w.low_0_1_fps, Some(24.0));
        assert_eq!(detect_translation_distrust("clean log"), (false, None));
    }

    #[test]
    fn parses_mk_dea6b5e_frame_pacing_and_spike_fields() {
        let line = "INFO exjin-pulse: schema_version=1 controller_mode=experimental frames=300 real_fps=28.0 \
low_1pct_fps=14.5 low_01pct_fps=10.2 prep_ms=3.25 pso_wait_ms=0.50 spike_cause=present \
gpu_exec_coverage_pct=100.0 frame_pacing_mode=adaptive frame_pacing_effective=adaptive_hold_yielded";
        let w = parse_telemetry_line(line).expect("should parse MK dea6b5e line");
        assert_eq!(w.low_1_fps, Some(14.5));
        assert_eq!(w.low_0_1_fps, Some(10.2));
        assert_eq!(w.prep_ms, Some(3.25));
        assert_eq!(w.pso_wait_ms, Some(0.5));
        assert_eq!(w.dominant_spike_cause.as_deref(), Some("present"));
        assert_eq!(w.gpu_exec_coverage_pct, Some(100.0));
        assert_eq!(w.frame_pacing_mode.as_deref(), Some("adaptive"));
        assert_eq!(w.frame_pacing_effective.as_deref(), Some("adaptive_hold_yielded"));
    }

    #[test]
    fn parses_v0114_phase_and_internal_vram_fields() {
        let line = "INFO exjin-pulse: frames=300 real_fps=32.0 vram_peak_mb=4600 vram_budget_min_mb=5120 \
internal_vram_mb=3100 window_phase=settings_transition frame_pacing_effective=unobserved";
        let w = parse_telemetry_line(line).expect("should parse v0.1.14 line");
        assert_eq!(w.vram_peak_mb, Some(4600));
        assert_eq!(w.internal_vram_mb, Some(3100));
        assert_eq!(w.window_phase.as_deref(), Some("settings_transition"));
        assert_eq!(w.frame_pacing_effective.as_deref(), Some("unobserved"));

        let missing = parse_telemetry_line("INFO exjin-pulse: frames=300 real_fps=32.0").unwrap();
        assert_eq!(missing.internal_vram_mb, None);
        assert_eq!(missing.window_phase, None);
    }

    #[test]
    fn parses_mk_8164eb6_dxgi_xefg_and_span_split_fields() {
        // Exact format emitted by MK 8164eb6 crates/larp-gpu/src/exjin/schema.rs::to_log_line()
        let line = "INFO exjin-pulse: schema_version=1 controller_mode=observe frames=300 real_fps=28.5 \
generated_fps=28.5 displayed_fps=57.0 p50_ms=34.2 p95_ms=42.8 p99_ms=51.4 max_ms=68.0 jitter_ms=3.1 \
stalls_50=4 stalls_100=0 stalls_250=0 thin_inline_ms=1.20 thin_sleep_ms=0.40 thin_close_ms=0.50 \
gpu_wait_ms=18.20 present_ms=4.10 residency_ms=0.30 vram_peak_mb=3820 vram_budget_min_mb=4600 \
shared_gpu_mem_mb=620 fg_backend=xefg fg_mult=2 fg_reserve_mb=480 fg_memory_overhead_mb=unknown \
ram_free_min_mb=4200 commit_free_min_mb=6100 pressure_max=1 raises=0 recoveries=0 \
dropped_samples=0 pulse_overhead_us=140 applied_actions=observe_only window_id=3 window_samples=300 \
window_start_frame=601 window_end_frame=900 window_mode=disjoint warmup=false \
gpu_exec_ms=26.40 compute_exec_ms=1.80 gpu_exec_dropped_spans=5 gpu_exec_mode=list_span_approx \
gpu_exec_alignment=recorded_frame_landed_window gpu_exec_incomplete=true gpu_exec_span_count=280 \
gpu_exec_contention_drops=2 gpu_exec_min_frame=601 gpu_exec_max_frame=900 \
process_working_set_mb=6400 process_commit_mb=12200 mean_ms=35.09 low_1pct_fps=19.4 low_01pct_fps=14.7 \
prep_ms=2.10 pso_wait_ms=0.00 spike_cause=gpu_wait gpu_exec_coverage_pct=93.3 \
frame_pacing_mode=balanced frame_pacing_effective=yielded_to_fg gpu_exec_overflow_drops=3 \
gpu_exec_skipped_lists=7 adapter_vram_used_mb=4912 adapter_vram_budget_mb=5280 \
adapter_vram_dedicated_mb=6001 xefg_presents=300 xefg_untagged=2 xefg_pauses=1 xefg_failed=0 \
xefg_sleep_ms=4.25 xefg_sleep_max_ms=11.50 xefg_last_result=-2147024809 xefg_last_enabled=true";
        let w = parse_telemetry_line(line).expect("should parse MK 8164eb6 line");
        // Legacy internal texture pool readings preserved separately from DXGI adapter VRAM
        assert_eq!(w.vram_peak_mb, Some(3820));
        assert_eq!(w.vram_budget_min_mb, Some(4600));
        assert_eq!(w.adapter_vram_used_mb, Some(4912));
        assert_eq!(w.adapter_vram_budget_mb, Some(5280));
        assert_eq!(w.adapter_vram_dedicated_mb, Some(6001));
        // GPU span drop split & alignment
        assert_eq!(w.gpu_exec_alignment.as_deref(), Some("recorded_frame_landed_window"));
        assert_eq!(w.gpu_exec_overflow_drops, Some(3));
        assert_eq!(w.gpu_exec_contention_drops, Some(2));
        assert_eq!(w.gpu_exec_skipped_lists, Some(7));
        assert!(w.timing_incomplete);
        // XeSS FG PresentStatus raw counters + negative HRESULT + tri-state bool
        assert_eq!(w.xefg_presents, Some(300));
        assert_eq!(w.xefg_untagged, Some(2));
        assert_eq!(w.xefg_pauses, Some(1));
        assert_eq!(w.xefg_failed, Some(0));
        assert_eq!(w.xefg_sleep_ms, Some(4.25));
        assert_eq!(w.xefg_sleep_max_ms, Some(11.50));
        assert_eq!(w.xefg_last_result, Some(-2147024809));
        assert_eq!(w.xefg_last_enabled, Some(true));
        // Unknown stays None, never coerced to 0 or false
        let unk = parse_telemetry_line(
            "INFO exjin-pulse: frames=300 real_fps=30.0 adapter_vram_used_mb=unknown \
xefg_presents=unknown xefg_last_result=unknown xefg_last_enabled=unknown",
        )
        .unwrap();
        assert_eq!(unk.adapter_vram_used_mb, None);
        assert_eq!(unk.xefg_presents, None);
        assert_eq!(unk.xefg_last_result, None);
        assert_eq!(unk.xefg_last_enabled, None);
    }

    #[test]
    fn parses_mk_890ba02_final_contract_fields() {
        let line = "INFO exjin-pulse: schema_version=1 controller_mode=experimental frames=300 real_fps=28.5 \
generated_fps=28.5 displayed_fps=57.0 presented_fps=57.0 p50_ms=34.2 p95_ms=42.8 p99_ms=51.4 \
max_ms=68.0 jitter_ms=3.1 stalls_50=4 stalls_100=0 stalls_250=0 \
thin_inline_ms=1.20 thin_sleep_ms=0.40 thin_close_ms=0.50 gpu_wait_ms=18.20 present_ms=4.10 residency_ms=0.30 \
vram_peak_mb=3820 vram_budget_min_mb=4600 shared_gpu_mem_mb=620 \
fg_backend=xefg fg_mult=2 fg_reserve_mb=480 fg_memory_overhead_mb=unknown \
ram_free_min_mb=4200 commit_free_min_mb=6100 pressure_max=1 raises=0 recoveries=0 \
dropped_samples=0 pulse_overhead_us=140 applied_actions=observe_only \
window_id=4 window_samples=300 window_start_frame=901 window_end_frame=1200 window_mode=disjoint warmup=false \
gpu_exec_ms=26.40 compute_exec_ms=1.80 gpu_exec_dropped_spans=5 gpu_exec_mode=list_span_approx \
gpu_exec_alignment=recorded_frame_landed_window gpu_exec_incomplete=false gpu_exec_span_count=290 \
gpu_exec_contention_drops=0 gpu_exec_min_frame=901 gpu_exec_max_frame=1200 \
process_working_set_mb=6400 process_commit_mb=12200 mean_ms=35.09 low_1pct_fps=19.4 low_01pct_fps=14.7 \
prep_ms=2.10 pso_wait_ms=0.00 spike_cause=gpu_wait gpu_exec_coverage_pct=96.7 \
frame_pacing_mode=adaptive frame_pacing_effective=yielded_to_fg \
gpu_exec_overflow_drops=0 gpu_exec_skipped_lists=0 \
adapter_vram_used_mb=4912 adapter_vram_budget_mb=5280 adapter_vram_dedicated_mb=6001 \
xefg_presents=300 xefg_untagged=2 xefg_pauses=1 xefg_failed=0 \
xefg_sleep_ms=4.25 xefg_sleep_max_ms=11.50 xefg_last_result=0 xefg_last_enabled=true \
phase=mixed title_pool_used_mb=3820 title_pool_budget_mb=4600 gpu_exec_out_of_window_spans=2 \
xefg_invalid_status=1 xefg_shown_valid_presents=299 \
stream_read_avg_ms=3.40 stream_q_oldest_ms=62 stream_late_resources=4 stream_missing_resources=1 \
flow_deadline_ms=36.50 flow_spike_active=true flow_owner=xess_fg_proxy xefg_telemetry_drops=3";
        let w = parse_telemetry_line(line).expect("should parse MK 890ba02 line");
        assert_eq!(w.phase.as_deref(), Some("mixed"));
        assert_eq!(w.window_phase.as_deref(), Some("mixed"));
        assert_eq!(w.title_pool_used_mb, Some(3820));
        assert_eq!(w.title_pool_budget_mb, Some(4600));
        assert_eq!(w.gpu_exec_out_of_window_spans, Some(2));
        assert!(w.timing_incomplete, "out-of-window spans must mark timing_incomplete");
        assert_eq!(w.presented_fps, Some(57.0));
        assert_eq!(w.xefg_invalid_status, Some(1));
        assert_eq!(w.xefg_shown_valid_presents, Some(299));
        assert_eq!(w.xefg_telemetry_drops, Some(3));
        assert_eq!(w.stream_read_avg_ms, Some(3.4));
        assert_eq!(w.stream_q_oldest_ms, Some(62));
        assert_eq!(w.stream_late_resources, Some(4));
        assert_eq!(w.stream_missing_resources, Some(1));
        assert_eq!(w.flow_deadline_ms, Some(36.5));
        assert_eq!(w.flow_spike_active, Some(true));
        assert_eq!(w.flow_owner.as_deref(), Some("xess_fg_proxy"));

        // Unknown gameplay phase and Flow fields remain None, never steady_gameplay or false.
        let unk = parse_telemetry_line(
            "INFO exjin-pulse: frames=300 real_fps=30.0 phase=unknown flow_deadline_ms=unknown \
flow_spike_active=unknown flow_owner=unknown xefg_telemetry_drops=unknown title_pool_used_mb=unknown",
        )
        .unwrap();
        assert_eq!(unk.phase, None);
        assert_eq!(unk.window_phase, None);
        assert_eq!(unk.flow_deadline_ms, None);
        assert_eq!(unk.flow_spike_active, None);
        assert_eq!(unk.flow_owner, None);
        assert_eq!(unk.xefg_telemetry_drops, None);
        assert_eq!(unk.title_pool_used_mb, None);
    }

    #[test]
    fn parses_mk_v0115_authority_acks_and_all_seven_states() {
        let line = "INFO exjin-pulse: schema_version=1 controller_mode=experimental policy_mode=advisory \
telemetry_active=true build_fingerprint=bb90bb6 session_id=sess-100-170000 \
frames=300 real_fps=31.2 window_id=1 window_samples=300 window_start_frame=301 window_end_frame=600 \
window_mode=disjoint warmup=false settings_ack_seq=9 \
settings_ack=draw_scale:0.8@received,frame_pacing:1@written,stream_policy:deadline@applied,\
vsync:1@effective,upscaler:1@pending_reset,texture_sharpness:2@pending_restart,rain_fix:1@unsupported,\
weird_key:x@bogus_state,malformed_no_colon,:empty_key@effective,empty_val:@written";
        let w = parse_telemetry_line(line).expect("should parse MK v0.1.15 line");
        assert_eq!(w.telemetry_active, Some(true));
        assert_eq!(w.policy_mode.as_deref(), Some("advisory"));
        assert_eq!(w.build_fingerprint.as_deref(), Some("bb90bb6"));
        assert_eq!(w.session_id.as_deref(), Some("sess-100-170000"));
        assert_eq!(w.settings_ack_seq, Some(9));
        assert_eq!(w.settings_ack.get("draw_scale").map(|a| (a.value.as_str(), a.state.as_str())), Some(("0.8", "received")));
        assert_eq!(w.settings_ack.get("frame_pacing").map(|a| (a.value.as_str(), a.state.as_str())), Some(("1", "written")));
        assert_eq!(w.settings_ack.get("stream_policy").map(|a| (a.value.as_str(), a.state.as_str())), Some(("deadline", "applied")));
        assert_eq!(w.settings_ack.get("vsync").map(|a| (a.value.as_str(), a.state.as_str())), Some(("1", "effective")));
        assert_eq!(w.settings_ack.get("upscaler").map(|a| (a.value.as_str(), a.state.as_str())), Some(("1", "pending_reset")));
        assert_eq!(w.settings_ack.get("texture_sharpness").map(|a| (a.value.as_str(), a.state.as_str())), Some(("2", "pending_restart")));
        assert_eq!(w.settings_ack.get("rain_fix").map(|a| (a.value.as_str(), a.state.as_str())), Some(("1", "unsupported")));
        // Unknown ack state must NEVER be promoted to applied/effective.
        assert_eq!(w.settings_ack.get("weird_key").map(|a| a.state.as_str()), Some("unknown"));
        assert!(!w.settings_ack.contains_key("malformed_no_colon"));
        assert!(!w.settings_ack.contains_key("empty_val"));
        assert!(parse_settings_ack("none").is_empty());
        assert!(parse_settings_ack("unknown").is_empty());

        // telemetry_active=false must stay explicit Some(false), never None/true.
        let disabled = parse_telemetry_line(
            "INFO exjin-pulse: frames=300 real_fps=30.0 telemetry_active=false policy_mode=advisory settings_ack=none settings_ack_seq=0",
        )
        .unwrap();
        assert_eq!(disabled.telemetry_active, Some(false));
        assert_eq!(disabled.policy_mode.as_deref(), Some("advisory"));
        assert!(disabled.settings_ack.is_empty());
        assert_eq!(disabled.settings_ack_seq, Some(0));
    }

    #[test]
    fn equal_ack_sequence_prefers_nonempty_snapshot_and_newer_empty_remains_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("exjin-test.log");
        let first = "INFO exjin-pulse: frames=300 real_fps=20 session_id=sess-a window_id=1 window_start_frame=1 window_end_frame=300 window_mode=disjoint telemetry_active=true settings_ack_seq=5 settings_ack=stream_policy:baseline@applied";
        let second = "INFO exjin-pulse: frames=300 real_fps=20 session_id=sess-a window_id=2 window_start_frame=301 window_end_frame=600 window_mode=disjoint telemetry_active=true settings_ack_seq=5 settings_ack=none";
        std::fs::write(&log_path, format!("{first}\n{second}\n")).unwrap();
        let snap = read_latest_from_dir(dir.path());
        assert_eq!(snap.latest_settings_ack_seq, Some(5));
        assert!(snap.latest_settings_ack.contains_key("stream_policy"));
        let newer = second.replace("window_id=2", "window_id=3")
            .replace("window_start_frame=301", "window_start_frame=601")
            .replace("window_end_frame=600", "window_end_frame=900")
            .replace("settings_ack_seq=5", "settings_ack_seq=6");
        std::fs::write(&log_path, format!("{first}\n{second}\n{newer}\n")).unwrap();
        let snap = read_latest_from_dir(dir.path());
        assert_eq!(snap.latest_settings_ack_seq, Some(6));
        assert!(snap.latest_settings_ack.is_empty());
    }

    #[test]
    fn rejects_stale_sessions_and_flags_out_of_order_ack_seq() {
        let log = "\
INFO exjin-pulse: frames=300 real_fps=25.0 session_id=sess-old window_id=1 window_start_frame=1 window_end_frame=300 window_mode=disjoint telemetry_active=true settings_ack=stream_policy:deadline@applied settings_ack_seq=5\n\
INFO exjin-pulse: frames=300 real_fps=30.0 session_id=sess-new window_id=1 window_start_frame=1 window_end_frame=300 window_mode=disjoint telemetry_active=true settings_ack=stream_policy:baseline@applied settings_ack_seq=4\n\
INFO exjin-pulse: frames=300 real_fps=31.0 session_id=sess-new window_id=2 window_start_frame=301 window_end_frame=600 window_mode=disjoint telemetry_active=true settings_ack=stream_policy:baseline@applied settings_ack_seq=2\n\
INFO exjin-pulse: frames=300 real_fps=NaN session_id=sess-new\n";
        let (wins, stale_dropped, ooo) = parse_telemetry_log_with_stats(log, 24);
        assert_eq!(stale_dropped, 1, "prior session window must be dropped on session_id transition");
        assert_eq!(wins.len(), 2, "only active session valid windows remain; NaN line ignored");
        assert_eq!(wins[0].session_id.as_deref(), Some("sess-new"));
        assert!(!wins[0].ack_out_of_order);
        assert!(wins[1].ack_out_of_order, "decreasing settings_ack_seq must be flagged out-of-order");
        assert_eq!(ooo, 1);

        // read_latest_from_dir must select highest in-order seq (4), NOT out-of-order seq (2).
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("exjin-test.log");
        std::fs::write(&log_path, log).unwrap();
        let snap = read_latest_from_dir(dir.path());
        assert_eq!(snap.active_session_id.as_deref(), Some("sess-new"));
        assert_eq!(snap.latest_settings_ack_seq, Some(4));
        assert_eq!(snap.stale_session_windows_dropped, 1);
        assert_eq!(snap.out_of_order_ack_windows, 1);
        assert_eq!(
            snap.latest_settings_ack.get("stream_policy").map(|a| a.value.as_str()),
            Some("baseline")
        );
    }
}

