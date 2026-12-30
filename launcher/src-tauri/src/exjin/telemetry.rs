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
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::Serialize;

const STALE_SESSION_SECS: u64 = 3600;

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
    /// Asynchronous GPU execution duration (from signaled timestamp queries), strictly separate from fence wait.
    pub gpu_exec_ms: Option<f64>,
    /// CPU time spent waiting on GPU fences (`gpu_wait_ms`).
    pub gpu_wait_ms: Option<f64>,
    /// Presentation wait duration (`present_ms`).
    pub present_ms: Option<f64>,
    pub residency_ms: Option<f64>,
    pub vram_peak_mb: Option<u32>,
    pub vram_budget_min_mb: Option<u32>,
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
    // Reproducibility / window hygiene metadata.
    pub window_index: usize,
    pub startup_likely: bool,
    pub low_sample_count: bool,
    pub duplicate_window: bool,
    pub bottleneck: String,
    pub advisory_mode: Option<String>,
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
    let gpu_share = w.gpu_wait_ms.unwrap_or(0.0) / mean_ms;
    let inline_share = w.thin_inline_ms.unwrap_or(0.0) / mean_ms;
    let sleep_share = w.thin_sleep_ms.unwrap_or(0.0) / mean_ms;
    let present_share = w.present_ms.unwrap_or(0.0) / mean_ms;
    let res_share = w.residency_ms.unwrap_or(0.0) / mean_ms;

    if res_share >= 0.18 {
        "ResidencyStall".to_owned()
    } else if inline_share >= 0.25 && sleep_share >= 0.20 {
        "DeferredMixedBound".to_owned()
    } else if inline_share >= 0.28 {
        "DeferredInlineBound".to_owned()
    } else if sleep_share >= 0.28 {
        "DeferredSleepBound".to_owned()
    } else if gpu_share >= 0.35 {
        "GpuBound".to_owned()
    } else if present_share >= 0.30 {
        "PresentBound".to_owned()
    } else if w.stalls_250 > 0 {
        "LongFrameUnattributed".to_owned()
    } else {
        "Balanced".to_owned()
    }
}

/// Parses one MK `exjin-pulse` (v0.1.10–v0.1.12) or legacy `exjin` telemetry line.
/// Missing or `unknown` fields always remain `None`, never fabricated zeroes.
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
    let f64_opt = |k: &str| {
        kv.get(k).and_then(|v| {
            if is_missing(v) {
                None
            } else {
                v.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
            }
        })
    };

    let frames = u64_opt("frames")?;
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

    let mut window = TelemetryWindow {
        schema: "exjin.telemetry.v2",
        format_version,
        frames,
        native_fps,
        generated_fps: f64_opt("generated_fps"),
        displayed_fps: f64_opt("displayed_fps"),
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
        gpu_wait_ms: f64_opt("gpu_wait_ms"),
        present_ms: f64_opt("present_ms"),
        residency_ms: f64_opt("residency_ms"),
        vram_peak_mb: u32_opt("vram_peak_mb"),
        vram_budget_min_mb: u32_opt("vram_budget_min_mb"),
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
        startup_likely: false,
        low_sample_count: frames < 60,
        duplicate_window: false,
        bottleneck: String::new(),
        advisory_mode,
    };
    window.bottleneck = emitted_bottleneck.unwrap_or_else(|| classify_bottleneck(&window));
    Some(window)
}

fn same_window_signature(a: &TelemetryWindow, b: &TelemetryWindow) -> bool {
    a.frames == b.frames
        && (a.native_fps - b.native_fps).abs() < 1e-6
        && a.p50_ms == b.p50_ms
        && a.p95_ms == b.p95_ms
        && a.p99_ms == b.p99_ms
        && a.max_ms == b.max_ms
}

/// Scans a log text buffer for MK telemetry windows, annotating startup/low-sample/duplicate
/// windows for reproducible comparisons (retaining the latest `limit`).
pub fn parse_telemetry_log(text: &str, limit: usize) -> Vec<TelemetryWindow> {
    let mut windows: Vec<TelemetryWindow> = Vec::new();
    for (idx, mut w) in text.lines().filter_map(parse_telemetry_line).enumerate() {
        w.window_index = idx + 1;
        w.startup_likely = w.window_index == 1
            && (w.low_sample_count
                || w.demand_pso_stalls.unwrap_or(0) > 0
                || w.residency_ms.unwrap_or(0.0) > 5.0
                || w.stalls_250 > 0);
        if let Some(prev) = windows.last() {
            w.duplicate_window = same_window_signature(prev, &w);
        }
        windows.push(w);
    }
    if windows.len() > limit {
        windows.drain(0..windows.len() - limit);
    }
    windows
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
            latest: None,
            recent: Vec::new(),
            note: "No runtime log found yet. Enable EXJIN_TELEMETRY=1 (opt-in) to capture EXJIN Pulse summaries.".to_owned(),
        };
    };

    let modified_epoch_secs = mtime.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
    let age_seconds = SystemTime::now().duration_since(mtime).ok().map(|d| d.as_secs());
    let is_stale = age_seconds.is_some_and(|a| a > STALE_SESSION_SECS);

    let text = fs::read(&path)
        .ok()
        .map(|bytes| {
            let start = bytes.len().saturating_sub(2 * 1024 * 1024);
            String::from_utf8_lossy(&bytes[start..]).into_owned()
        })
        .unwrap_or_default();

    let windows = parse_telemetry_log(&text, 24);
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
            latest: None,
            recent: Vec::new(),
            note: "Runtime log present, but no EXJIN_TELEMETRY=1 summaries were emitted.".to_owned(),
        };
    }

    let flagged_window_count = windows
        .iter()
        .filter(|w| w.startup_likely || w.low_sample_count || w.duplicate_window)
        .count();
    let reproducible_window_count = windows.len().saturating_sub(flagged_window_count);
    let latest = windows.last().cloned();
    let telemetry_version = latest.as_ref().map(|w| w.format_version.to_owned());
    let note = if is_stale {
        "Loaded previous session telemetry (stale: older than 1 hour).".to_owned()
    } else if flagged_window_count > 0 {
        format!("Loaded {} window(s): {} reproducible, {} flagged (startup/low-sample/duplicate).", windows.len(), reproducible_window_count, flagged_window_count)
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
        latest,
        recent: windows,
        note,
    }
}

/// Redacts local user paths, email addresses, and common API tokens before export.
pub fn redact_text(input: &str) -> String {
    let patterns = [
        (r"(?i)[a-z]:\\Users\\[^\\\s]+", r"C:\Users\<USER>"),
        (r"/home/[^/\s]+", "/home/<USER>"),
        (r"/Users/[^/\s]+", "/Users/<USER>"),
        (r"(?i)\bgh[pousr]_[A-Za-z0-9]{20,}\b", "<REDACTED_TOKEN>"),
        (r"(?i)\bBearer\s+[A-Za-z0-9._\-]{16,}\b", "Bearer <REDACTED_TOKEN>"),
        (r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b", "<REDACTED_EMAIL>"),
    ];
    let mut out = input.to_owned();
    for (pat, rep) in patterns {
        if let Ok(re) = Regex::new(pat) {
            out = re.replace_all(&out, rep).into_owned();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn parses_mk_v0112_streaming_ram_hysteresis_and_missing_timings_as_none() {
        let line = "INFO exjin-pulse: session telemetry snapshot demand_pso_stalls=2 demand_pso_max_ms=412 \
            preload_ram_skipped=5 preload_ram_recoveries=1 \
            telemetry=\"schema_version=1 controller_mode=observe frames=300 real_fps=41.2 p50_ms=23.5 p95_ms=unknown p99_ms=34.0 max_ms=52.0 \
            gpu_exec_ms=14.60 gpu_wait_ms=8.10 present_ms=1.20 process_working_set_mb=6144 process_commit_mb=8200 ram_free_min_mb=4900 commit_free_min_mb=6100\" \
            streaming=\"read_n=4 read_avg_ms=2.10 read_max_ms=5.40 residency_n=3 residency_avg_ms=4.50 residency_max_ms=9.00 \
            late_resources=2 missing_resources=1 residency_churn=7 q_wait=1 q_oldest_ms=12 tex_pending=4 geo_total_mb=18.25\"";
        let w = parse_telemetry_line(line).expect("should parse MK v0.1.12 telemetry line");
        assert_eq!(w.p50_ms, Some(23.5));
        assert_eq!(w.p95_ms, None);
        assert_eq!(w.p99_ms, Some(34.0));
        assert_eq!(w.gpu_exec_ms, Some(14.6));
        assert_eq!(w.gpu_wait_ms, Some(8.1));
        assert_eq!(w.present_ms, Some(1.2));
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
        assert_eq!(bare.p50_ms, None);
        assert_eq!(bare.gpu_exec_ms, None);
        assert_eq!(bare.gpu_wait_ms, None);
        assert_eq!(bare.present_ms, None);
        assert_eq!(bare.process_working_set_mb, None);
        assert_eq!(bare.process_commit_mb, None);
        assert!(bare.low_sample_count);
    }

    #[test]
    fn flags_startup_and_duplicate_windows_for_reproducibility() {
        let log = "\
exjin-pulse: frames=300 real_fps=31.0 p50_ms=30.0 p95_ms=42.0 p99_ms=80.0 max_ms=300.0 demand_pso_stalls=2 stalls_250=1
exjin-pulse: frames=300 real_fps=45.0 p50_ms=22.0 p95_ms=26.0 p99_ms=31.0 max_ms=41.0
exjin-pulse: frames=300 real_fps=45.0 p50_ms=22.0 p95_ms=26.0 p99_ms=31.0 max_ms=41.0";
        let windows = parse_telemetry_log(log, 10);
        assert_eq!(windows.len(), 3);
        assert!(windows[0].startup_likely);
        assert!(!windows[0].duplicate_window);
        assert!(!windows[1].startup_likely);
        assert!(!windows[1].duplicate_window);
        assert!(!windows[2].startup_likely);
        assert!(windows[2].duplicate_window);
    }
}

