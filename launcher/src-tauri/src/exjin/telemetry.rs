// SPDX-License-Identifier: GPL-3.0-or-later
//! EXJIN telemetry parser & diagnostics exporter (Antigravity_FK, v0.1.10).
//!
//! Consumes MK's opt-in runtime telemetry log format from
//! `crates/larp-gpu/src/exjin/telemetry.rs` (`EXJIN_TELEMETRY=1`):
//!
//! `frames=300 real_fps=59.8 p50_ms=16.6 p95_ms=18.2 p99_ms=22.4 max_ms=41.0
//!  jitter_ms=0.8 stalls_50=0 stalls_100=0 stalls_250=0 thin_inline_ms=1.20
//!  thin_sleep_ms=0.40 thin_close_ms=0.80 gpu_wait_ms=6.50 present_ms=1.10
//!  residency_ms=0.20 vram_peak_mb=4810 vram_budget_min_mb=5120
//!  ram_free_min_mb=6200 pressure_max=1 raises=1 recoveries=1`
//!
//! Unavailable metrics remain `None` (`null` in JSON) — never fabricated.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryWindow {
    pub schema: &'static str,
    pub frames: u64,
    pub real_fps: f64,
    /// Only populated when the runtime explicitly reports generated/displayed FPS.
    pub generated_fps: Option<f64>,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub jitter_ms: f64,
    pub stalls_50: u64,
    pub stalls_100: u64,
    pub stalls_250: u64,
    pub thin_inline_ms: f64,
    pub thin_sleep_ms: f64,
    pub thin_close_ms: f64,
    pub gpu_wait_ms: f64,
    pub present_ms: f64,
    pub residency_ms: f64,
    pub vram_peak_mb: Option<u32>,
    pub vram_budget_min_mb: Option<u32>,
    /// Populated only when explicitly emitted by the runtime.
    pub fg_memory_overhead_mb: Option<u32>,
    /// Populated only when explicitly emitted by the runtime.
    pub shared_gpu_mem_mb: Option<u32>,
    pub ram_free_min_mb: Option<u32>,
    pub pressure_max: u32,
    pub raises: u32,
    pub recoveries: u32,
    pub bottleneck: String,
    pub advisory_mode: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTelemetrySnapshot {
    pub schema: &'static str,
    pub available: bool,
    pub source_file: Option<String>,
    pub window_count: usize,
    pub latest: Option<TelemetryWindow>,
    pub recent: Vec<TelemetryWindow>,
    pub note: String,
}

fn parse_kv(line: &str) -> BTreeMap<&str, &str> {
    let mut map = BTreeMap::new();
    for token in line.split_whitespace() {
        let clean = token.trim_matches(|c| matches!(c, '"' | ',' | ';'));
        if let Some((k, v)) = clean.split_once('=') {
            map.insert(k, v.trim_matches(|c| matches!(c, '"' | ',' | ';')));
        }
    }
    map
}

fn classify_bottleneck(w: &TelemetryWindow) -> String {
    let mean_ms = if w.real_fps > 0.0 { 1000.0 / w.real_fps } else { 0.0 };
    if mean_ms <= 0.0 {
        return "Unavailable".to_owned();
    }
    let gpu_share = w.gpu_wait_ms / mean_ms;
    let inline_share = w.thin_inline_ms / mean_ms;
    let sleep_share = w.thin_sleep_ms / mean_ms;
    let present_share = w.present_ms / mean_ms;
    let res_share = w.residency_ms / mean_ms;

    if res_share >= 0.18 || w.stalls_250 > 0 {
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
    } else {
        "Balanced".to_owned()
    }
}

/// Parses one MK `exjin: session telemetry` line, returning `None` if unrelated.
pub fn parse_telemetry_line(line: &str) -> Option<TelemetryWindow> {
    if !line.contains("real_fps=") || !line.contains("frames=") {
        return None;
    }
    let kv = parse_kv(line);
    let u64_opt = |k: &str| kv.get(k).and_then(|v| v.parse::<u64>().ok());
    let u32_nz = |k: &str| kv.get(k).and_then(|v| v.parse::<u32>().ok()).filter(|&n| n > 0);
    let f64_opt = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());

    let frames = u64_opt("frames")?;
    let real_fps = f64_opt("real_fps")?;
    let advisory_mode = kv.get("mode").map(|s| (*s).to_owned());
    let emitted_bottleneck = kv
        .get("bottleneck")
        .map(|s| s.trim_matches(|c| matches!(c, '?' | '"' | ',')).to_owned());

    let mut window = TelemetryWindow {
        schema: "exjin.telemetry.v1",
        frames,
        real_fps,
        generated_fps: f64_opt("generated_fps").or_else(|| f64_opt("displayed_fps")),
        p50_ms: f64_opt("p50_ms").unwrap_or(0.0),
        p95_ms: f64_opt("p95_ms").unwrap_or(0.0),
        p99_ms: f64_opt("p99_ms").unwrap_or(0.0),
        max_ms: f64_opt("max_ms").unwrap_or(0.0),
        jitter_ms: f64_opt("jitter_ms").unwrap_or(0.0),
        stalls_50: u64_opt("stalls_50").unwrap_or(0),
        stalls_100: u64_opt("stalls_100").unwrap_or(0),
        stalls_250: u64_opt("stalls_250").unwrap_or(0),
        thin_inline_ms: f64_opt("thin_inline_ms").unwrap_or(0.0),
        thin_sleep_ms: f64_opt("thin_sleep_ms").unwrap_or(0.0),
        thin_close_ms: f64_opt("thin_close_ms").unwrap_or(0.0),
        gpu_wait_ms: f64_opt("gpu_wait_ms").unwrap_or(0.0),
        present_ms: f64_opt("present_ms").unwrap_or(0.0),
        residency_ms: f64_opt("residency_ms").unwrap_or(0.0),
        vram_peak_mb: u32_nz("vram_peak_mb"),
        vram_budget_min_mb: u32_nz("vram_budget_min_mb"),
        fg_memory_overhead_mb: u32_nz("fg_overhead_mb"),
        shared_gpu_mem_mb: u32_nz("shared_gpu_mb"),
        ram_free_min_mb: u32_nz("ram_free_min_mb"),
        pressure_max: u32_nz("pressure_max").unwrap_or(0),
        raises: u32_nz("raises").unwrap_or(0),
        recoveries: u32_nz("recoveries").unwrap_or(0),
        bottleneck: String::new(),
        advisory_mode,
    };
    window.bottleneck = emitted_bottleneck.unwrap_or_else(|| classify_bottleneck(&window));
    Some(window)
}

/// Scans a log text buffer for MK telemetry windows (retaining the latest `limit`).
pub fn parse_telemetry_log(text: &str, limit: usize) -> Vec<TelemetryWindow> {
    let mut windows: Vec<TelemetryWindow> = text.lines().filter_map(parse_telemetry_line).collect();
    if windows.len() > limit {
        windows.drain(0..windows.len() - limit);
    }
    windows
}

/// Reads the most recent telemetry log from `log_dir` if present (non-invasive).
pub fn read_latest_from_dir(log_dir: &Path) -> SessionTelemetrySnapshot {
    let mut newest: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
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
            if let Ok(meta) = entry.metadata() {
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                if newest.as_ref().is_none_or(|(t, _)| mtime > *t) {
                    newest = Some((mtime, path));
                }
            }
        }
    }

    let Some((_, path)) = newest else {
        return SessionTelemetrySnapshot {
            schema: "exjin.telemetry.v1",
            available: false,
            source_file: None,
            window_count: 0,
            latest: None,
            recent: Vec::new(),
            note: "No runtime log found yet. Enable EXJIN_TELEMETRY=1 on the next run to capture live pacing summaries.".to_owned(),
        };
    };

    // Read up to the last 2 MiB to keep UI polling lightweight.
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
            schema: "exjin.telemetry.v1",
            available: false,
            source_file,
            window_count: 0,
            latest: None,
            recent: Vec::new(),
            note: "Runtime log present, but no EXJIN_TELEMETRY=1 summaries were emitted yet.".to_owned(),
        };
    }

    let latest = windows.last().cloned();
    SessionTelemetrySnapshot {
        schema: "exjin.telemetry.v1",
        available: true,
        source_file,
        window_count: windows.len(),
        latest,
        recent: windows,
        note: "Loaded measured windows emitted by MK's EXJIN runtime telemetry.".to_owned(),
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
    fn parses_mk_telemetry_summary_and_keeps_missing_fields_none() {
        let line = "INFO exjin: session telemetry and scheduling advisory mode=observe bottleneck=GpuBound \
            frames=300 real_fps=52.4 p50_ms=18.9 p95_ms=22.1 p99_ms=27.5 max_ms=54.2 jitter_ms=1.1 \
            stalls_50=1 stalls_100=0 stalls_250=0 thin_inline_ms=1.40 thin_sleep_ms=0.30 thin_close_ms=0.60 \
            gpu_wait_ms=9.20 present_ms=0.90 residency_ms=0.10 vram_peak_mb=4920 vram_budget_min_mb=5120 \
            ram_free_min_mb=0 pressure_max=2 raises=3 recoveries=1";
        let w = parse_telemetry_line(line).expect("should parse MK line");
        assert_eq!(w.frames, 300);
        assert_eq!(w.real_fps, 52.4);
        assert_eq!(w.generated_fps, None);
        assert_eq!(w.fg_memory_overhead_mb, None);
        assert_eq!(w.shared_gpu_mem_mb, None);
        assert_eq!(w.ram_free_min_mb, None);
        assert_eq!(w.vram_peak_mb, Some(4920));
        assert_eq!(w.vram_budget_min_mb, Some(5120));
        assert_eq!(w.bottleneck, "GpuBound");
        assert_eq!(w.advisory_mode.as_deref(), Some("observe"));
        assert!(parse_telemetry_line("unrelated log message").is_none());
    }

    #[test]
    fn redacts_paths_emails_and_tokens() {
        let raw = r"C:\Users\Alice\EXJIN /home/bob/data alice@example.com ghp_1234567890abcdefghijklmnop1234";
        let clean = redact_text(raw);
        assert!(!clean.contains("Alice"));
        assert!(!clean.contains("bob"));
        assert!(!clean.contains("alice@example.com"));
        assert!(!clean.contains("ghp_"));
    }
}
