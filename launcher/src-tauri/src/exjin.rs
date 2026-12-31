// SPDX-License-Identifier: GPL-3.0-or-later
//! EXJIN original native launcher backend subsystems (Antigravity_FK, v0.1.10).
//!
//! Security & reliability guarantees:
//! - Resolves cache and mod roots exclusively from validated backend configuration
//!   (`config::Config::load(&state.base)`), never trusting arbitrary frontend paths.
//! - Rejects symlinks, junctions, reparse points (including ancestors), and `..`
//!   traversal across all filesystem operations.
//! - Blocks destructive cache cleanup while game, shader prep, benchmark, or
//!   updater operations are active.
//! - Persists opt-in runtime telemetry/advisory preferences strictly OFF by
//!   default in `<base>/exjin-prefs.json` using atomic exclusive writes.

pub mod advisor;
pub mod cache;
pub mod mod_import;
pub mod telemetry;
pub mod update_policy;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::{begin_operation, config, hardware, mods, settings, updater, Launcher, Reply};

const PREFS_FILE: &str = "exjin-prefs.json";
const DEFAULT_TELEMETRY_WINDOW: u64 = 300;
const MIN_TELEMETRY_WINDOW: u64 = 30;
const MAX_TELEMETRY_WINDOW: u64 = 3_600;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExjinRuntimePrefs {
    /// Opt-in `EXJIN_TELEMETRY=1` (strictly `false` by default).
    #[serde(default)]
    pub telemetry_enabled: bool,
    /// Opt-in `EXJIN_MODE` (`"off" | "observe" | "experimental"`, default `"off"`).
    #[serde(default = "default_policy_mode")]
    pub adaptive_policy: String,
    /// Opt-in `EXJIN_TELEMETRY_WINDOW` (clamped `30..=3600`, default `300`).
    #[serde(default = "default_window")]
    pub telemetry_window: u64,
    /// Command-list translation test override. Inherit keeps the runtime's
    /// default and any deliberate external diagnostic override.
    #[serde(default = "default_translation_mode")]
    pub translation_mode: String,
    /// Verified runtime `EXJIN_PC_HEAP_MB` override (`"auto" | "32" | "64" | "128"`).
    /// `"auto"` leaves the env var unset so adaptive sizing runs automatically.
    #[serde(default = "default_pc_heap_mb")]
    pub pc_heap_mb: String,
    /// Verified runtime `EXJIN_FRAME_PACING_MODE` (`"default" | "balanced" | "low_latency" | "adaptive"`).
    /// `"default"` leaves the env var unset to preserve exact upstream baseline behavior.
    #[serde(default = "default_frame_pacing_mode")]
    pub frame_pacing_mode: String,
    /// Verified runtime `EXJIN_STREAM_POLICY` (`"baseline" | "deadline"`, default `"baseline"`).
    /// `"baseline"` leaves the env var unset to preserve exact upstream DirectStorage scheduling.
    #[serde(default = "default_stream_policy")]
    pub stream_policy: String,
    /// Opt-in `EXJIN_GPU_TIMESTAMPS` (off by default; explicit saved On is preserved).
    /// Basic telemetry remains independent from command-list GPU timestamp queries.
    #[serde(default)]
    pub gpu_timestamps: bool,
    /// Startup weather default (`"dynamic" | "clear" | "cloudy" | "overcast" | "rain" | "storm" | "fog"`).
    /// Requires build 1.0.2.1 + `LARP_WEATHER_FIX=1`. Live in-game changes go through F10 (`environment.rs`).
    #[serde(default = "default_weather_mode")]
    pub weather_mode: String,
    /// Startup time-of-day default (`"auto" | "morning" | "afternoon" | "sunset" | "night" | "custom"`).
    #[serde(default = "default_time_mode")]
    pub time_mode: String,
    /// Startup custom hour (`0.0..=23.999`, default `12.0`) when `time_mode == "custom"`.
    #[serde(default = "default_time_hour")]
    pub time_hour: f32,
    /// Startup non-pausing time freeze (`EXJIN_TIME_FREEZE=1`, default `false`).
    #[serde(default)]
    pub time_freeze: bool,
}

fn default_policy_mode() -> String {
    "off".to_owned()
}

fn default_translation_mode() -> String {
    "inherit".to_owned()
}

fn default_pc_heap_mb() -> String {
    "auto".to_owned()
}

fn default_frame_pacing_mode() -> String {
    "default".to_owned()
}

fn default_stream_policy() -> String {
    "baseline".to_owned()
}

fn default_weather_mode() -> String {
    "dynamic".to_owned()
}

fn default_time_mode() -> String {
    "auto".to_owned()
}

fn default_time_hour() -> f32 {
    12.0
}

fn translation_env_value(mode: &str) -> Option<&'static str> {
    match mode {
        "direct" => Some("0"),
        "deferred" => Some("1"),
        "auto" => Some("auto"),
        _ => None,
    }
}

fn pc_heap_env_value(mode: &str) -> Option<&'static str> {
    match mode {
        "32" => Some("32"),
        "64" => Some("64"),
        "128" => Some("128"),
        _ => None,
    }
}

fn frame_pacing_env_value(mode: &str) -> Option<&'static str> {
    match mode {
        "balanced" => Some("balanced"),
        "low_latency" => Some("low_latency"),
        "adaptive" => Some("adaptive"),
        _ => None,
    }
}

fn stream_policy_env_value(mode: &str) -> Option<&'static str> {
    match mode {
        "deadline" => Some("deadline"),
        _ => None,
    }
}

fn default_window() -> u64 {
    DEFAULT_TELEMETRY_WINDOW
}

impl Default for ExjinRuntimePrefs {
    fn default() -> Self {
        Self {
            telemetry_enabled: false,
            adaptive_policy: default_policy_mode(),
            telemetry_window: DEFAULT_TELEMETRY_WINDOW,
            translation_mode: default_translation_mode(),
            pc_heap_mb: default_pc_heap_mb(),
            frame_pacing_mode: default_frame_pacing_mode(),
            stream_policy: default_stream_policy(),
            gpu_timestamps: false,
            weather_mode: default_weather_mode(),
            time_mode: default_time_mode(),
            time_hour: default_time_hour(),
            time_freeze: false,
        }
    }
}

pub fn sanitize_prefs(mut prefs: ExjinRuntimePrefs) -> ExjinRuntimePrefs {
    prefs.adaptive_policy = match prefs.adaptive_policy.trim().to_ascii_lowercase().as_str() {
        "observe" | "advisory" => "observe".to_owned(),
        "experimental" => "experimental".to_owned(),
        _ => "off".to_owned(),
    };
    prefs.translation_mode = match prefs.translation_mode.trim().to_ascii_lowercase().as_str() {
        "direct" => "direct".to_owned(),
        "deferred" => "deferred".to_owned(),
        "auto" => "auto".to_owned(),
        _ => default_translation_mode(),
    };
    prefs.pc_heap_mb = match prefs.pc_heap_mb.trim() {
        "32" => "32".to_owned(),
        "64" => "64".to_owned(),
        "128" => "128".to_owned(),
        _ => default_pc_heap_mb(),
    };
    prefs.frame_pacing_mode = match prefs.frame_pacing_mode.trim().to_ascii_lowercase().as_str() {
        "balanced" | "smooth" => "balanced".to_owned(),
        "low_latency" | "low-latency" | "lowlatency" | "ll" => "low_latency".to_owned(),
        "adaptive" | "experimental_adaptive" | "experimental" => "adaptive".to_owned(),
        _ => default_frame_pacing_mode(),
    };
    prefs.stream_policy = match prefs.stream_policy.trim().to_ascii_lowercase().as_str() {
        "deadline" | "exjin" | "1" => "deadline".to_owned(),
        _ => default_stream_policy(),
    };
    prefs.weather_mode = match prefs.weather_mode.trim().to_ascii_lowercase().as_str() {
        "clear" | "sunny" | "extrasunny" => "clear".to_owned(),
        "cloudy" | "clouds" => "cloudy".to_owned(),
        "overcast" => "overcast".to_owned(),
        "rain" | "drizzle" | "shower" | "showers" => "rain".to_owned(),
        "storm" | "thunderstorm" | "thunder" => "storm".to_owned(),
        "fog" | "foggy" | "mist" | "haze" => "fog".to_owned(),
        _ => default_weather_mode(),
    };
    prefs.time_mode = match prefs.time_mode.trim().to_ascii_lowercase().as_str() {
        "morning" => "morning".to_owned(),
        "afternoon" => "afternoon".to_owned(),
        "sunset" => "sunset".to_owned(),
        "night" => "night".to_owned(),
        "custom" => "custom".to_owned(),
        _ => default_time_mode(),
    };
    prefs.time_hour = if prefs.time_hour.is_finite() {
        prefs.time_hour.clamp(0.0, 23.999)
    } else {
        default_time_hour()
    };
    prefs.telemetry_window = prefs
        .telemetry_window
        .clamp(MIN_TELEMETRY_WINDOW, MAX_TELEMETRY_WINDOW);
    prefs
}

pub fn load_runtime_prefs(base: &Path) -> ExjinRuntimePrefs {
    let path = base.join(PREFS_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return ExjinRuntimePrefs::default();
    };
    serde_json::from_slice::<ExjinRuntimePrefs>(&bytes)
        .map(sanitize_prefs)
        .unwrap_or_default()
}

/// Applies validated runtime environment configuration for launcher-managed sessions.
///
/// Mirrors MK v0.1.15 (`471c582`..`c7223dd`) independent authority contract:
/// - Always sets `EXJIN_MODE=off|observe|experimental` explicitly.
/// - Always sets `EXJIN_TELEMETRY=0|1` explicitly (independent of `EXJIN_MODE`).
/// - Always removes legacy `EXJIN_ADAPTIVE_POLICY` so stale shell flags cannot conflict.
/// - Clears inherited `EXJIN_FRAME_PACING_MODE`, `EXJIN_STREAM_POLICY`, `EXJIN_PC_HEAP_MB`,
///   `EXJIN_TELEMETRY_WINDOW`, and `EXJIN_WEATHER`/`EXJIN_TIME*` when set to their defaults,
///   while preserving `"inherit"` behavior for `LARP_DEFER_LISTS`.
/// - Startup environment variables are NEVER treated as live controls; live weather/time edits
///   go through F10 (`apps/larp/src/environment.rs`).
#[allow(dead_code)]
pub fn apply_runtime_prefs_env(cmd: &mut std::process::Command, base: &Path) {
    let prefs = load_runtime_prefs(base);
    if let Some(mode) = translation_env_value(&prefs.translation_mode) {
        cmd.env("LARP_DEFER_LISTS", mode);
    }
    if let Some(heap) = pc_heap_env_value(&prefs.pc_heap_mb) {
        cmd.env("EXJIN_PC_HEAP_MB", heap);
    } else {
        cmd.env_remove("EXJIN_PC_HEAP_MB");
    }
    if let Some(fp) = frame_pacing_env_value(&prefs.frame_pacing_mode) {
        cmd.env("EXJIN_FRAME_PACING_MODE", fp);
    } else {
        cmd.env_remove("EXJIN_FRAME_PACING_MODE");
    }
    if let Some(sp) = stream_policy_env_value(&prefs.stream_policy) {
        cmd.env("EXJIN_STREAM_POLICY", sp);
    } else {
        cmd.env_remove("EXJIN_STREAM_POLICY");
    }

    // Startup environment defaults for build 1.0.2.1 + LARP_WEATHER_FIX=1.
    if prefs.weather_mode != "dynamic" {
        cmd.env("EXJIN_WEATHER", &prefs.weather_mode);
    } else {
        cmd.env_remove("EXJIN_WEATHER");
    }
    if prefs.time_mode != "auto" {
        cmd.env("EXJIN_TIME", &prefs.time_mode);
    } else {
        cmd.env_remove("EXJIN_TIME");
    }
    if prefs.time_mode == "custom" {
        cmd.env("EXJIN_TIME_HOUR", format!("{:.3}", prefs.time_hour));
    } else {
        cmd.env_remove("EXJIN_TIME_HOUR");
    }
    if prefs.time_freeze {
        cmd.env("EXJIN_TIME_FREEZE", "1");
    } else {
        cmd.env_remove("EXJIN_TIME_FREEZE");
    }

    // Explicit independent authority (MK 471c582 / bb90bb6): never leak stale legacy flags.
    cmd.env_remove("EXJIN_ADAPTIVE_POLICY");
    cmd.env("EXJIN_MODE", &prefs.adaptive_policy);
    cmd.env("EXJIN_TELEMETRY", if prefs.telemetry_enabled { "1" } else { "0" });
    cmd.env("EXJIN_GPU_TIMESTAMPS", if prefs.telemetry_enabled && prefs.gpu_timestamps { "1" } else { "0" });
    if prefs.telemetry_enabled || prefs.adaptive_policy != "off" {
        cmd.env("EXJIN_TELEMETRY_WINDOW", prefs.telemetry_window.to_string());
    } else {
        cmd.env_remove("EXJIN_TELEMETRY_WINDOW");
    }
}

/// Effective runtime `ControllerMode` implied by launcher preferences, mirroring
/// MK v0.1.15 (`471c582`..`bb90bb6`) independent `EXJIN_MODE` / `EXJIN_TELEMETRY` authority.
/// `EXJIN_TELEMETRY=1` with `EXJIN_MODE=off` keeps policy authority strictly `"off"`.
#[allow(dead_code)]
pub fn effective_controller_authority(prefs: &ExjinRuntimePrefs) -> &'static str {
    let clean = sanitize_prefs(prefs.clone());
    match clean.adaptive_policy.as_str() {
        "experimental" => "experimental",
        "observe" => "observe",
        _ => "off",
    }
}

/// Whether telemetry emission is active independently of `EXJIN_MODE`.
#[allow(dead_code)]
pub fn effective_telemetry_active(prefs: &ExjinRuntimePrefs) -> bool {
    prefs.telemetry_enabled
}

fn load_trusted_config(base: &Path) -> Reply<config::Config> {
    config::Config::load(base).map_err(|e| format!("Cannot load validated backend configuration: {e}"))
}

fn resolve_trusted_cache_dir(base: &Path) -> Reply<PathBuf> {
    let cfg = load_trusted_config(base)?;
    if cfg.paths.cache_dir.as_os_str().is_empty() {
        return Err("No cache folder is configured yet.".into());
    }
    cache::validate_safe_absolute_dir(&cfg.paths.cache_dir, false)?;
    Ok(cfg.paths.cache_dir)
}

fn resolve_trusted_mod_destination(
    base: &Path,
    dest_kind: mod_import::ModDestinationKind,
) -> Reply<(config::Config, PathBuf)> {
    let cfg = load_trusted_config(base)?;
    let target = match dest_kind {
        mod_import::ModDestinationKind::Extra => {
            if cfg.paths.mods_dir.as_os_str().is_empty() {
                return Err("No extra mods folder is configured.".into());
            }
            mods::validate_extra_dir(&cfg, &cfg.paths.mods_dir).map_err(|e| e.to_string())?
        }
        mod_import::ModDestinationKind::Default => {
            let runner_dir = cfg
                .paths
                .larp_exe
                .parent()
                .filter(|p| p.is_absolute())
                .ok_or_else(|| "Configure the EXJIN/VODKA runtime executable path first.".to_owned())?;
            runner_dir.join("mods")
        }
        mod_import::ModDestinationKind::VisePlugin => {
            mods::open_target(&cfg, "plugins").map_err(|e| e.to_string())?
        }
        mod_import::ModDestinationKind::ViseScript => {
            mods::open_target(&cfg, "scripts").map_err(|e| e.to_string())?
        }
    };
    cache::validate_safe_absolute_dir(&target, false)?;
    Ok((cfg, target))
}

#[tauri::command]
pub async fn exjin_system_snapshot(state: State<'_, Launcher>) -> Reply<advisor::SystemAdvisorSnapshot> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = load_trusted_config(&base)?;
        let hw = hardware::detect();
        let dedicated = hw.vram_bytes.map(|b| b as u64);
        let (tier_hint, evidence) = advisor::classify_tier(dedicated);
        let cache_storage = (!cfg.paths.cache_dir.as_os_str().is_empty())
            .then(|| advisor::detect_storage(&cfg.paths.cache_dir))
            .flatten();
        let game_storage = (!cfg.paths.game_dir.as_os_str().is_empty())
            .then(|| advisor::detect_storage(&cfg.paths.game_dir))
            .flatten();

        Ok(advisor::SystemAdvisorSnapshot {
            schema: "exjin.advisor.v1",
            gpu_name: hw.gpu,
            gpu_arch: hw.arch,
            vendor_id: hw.vendor_id,
            driver_version: hw.driver_version,
            dedicated_vram_bytes: dedicated,
            // Shared GPU memory & live driver budget require DXGI QueryVideoMemoryInfo
            // (supplied by MK's runtime telemetry when running). Never fabricate.
            shared_gpu_memory_bytes: None,
            driver_reported_budget_bytes: None,
            cpu: advisor::detect_cpu_topology(hw.logical_cores),
            memory: advisor::detect_system_memory(),
            cache_storage,
            game_storage,
            tier_hint,
            evidence,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_scan_caches(state: State<'_, Launcher>) -> Reply<cache::CacheScanReport> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cache_dir = resolve_trusted_cache_dir(&base)?;
        Ok(cache::scan_cache_dir(&cache_dir, Some(env!("CARGO_PKG_VERSION"))))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_clean_caches(
    state: State<'_, Launcher>,
    bucket_ids: Vec<String>,
    confirmed: bool,
    allow_compatible: bool,
) -> Reply<cache::CacheCleanResult> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (_op, _settings) = begin_operation(&state, "Another launcher operation is in progress")?;
        if state.runner.busy() {
            return Err("Stop the game or shader preparation before cleaning cache files.".into());
        }
        if state.benchmark.active.load(Ordering::Acquire) {
            return Err("Stop the active benchmark before cleaning cache files.".into());
        }
        if updater::busy() {
            return Err("Wait for the active update to finish before cleaning cache files.".into());
        }
        let cache_dir = resolve_trusted_cache_dir(&state.base)?;
        cache::clean_selected(
            &cache_dir,
            &bucket_ids,
            confirmed,
            allow_compatible,
            Some(env!("CARGO_PKG_VERSION")),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_import_local_mod(
    state: State<'_, Launcher>,
    request: mod_import::LocalModImportRequest,
) -> Reply<mod_import::LocalModImportResult> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (_op, _settings) = begin_operation(&state, "Another launcher operation is in progress")?;
        if state.runner.busy() {
            return Err("Close the game before importing local mods.".into());
        }
        if updater::busy() {
            return Err("Wait for the active update to finish before importing local mods.".into());
        }
        let dest_kind = if request.destination_kind == mod_import::ModDestinationKind::Default && request.use_extra_mods_dir {
            mod_import::ModDestinationKind::Extra
        } else {
            request.destination_kind
        };
        let (_cfg, trusted_dst) = resolve_trusted_mod_destination(&state.base, dest_kind)?;
        let mut req = request;
        req.destination_kind = dest_kind;
        mod_import::import_local_mod_into(&req, &trusted_dst)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_preview_local_mod(
    state: State<'_, Launcher>,
    source_path: String,
    destination_kind: Option<mod_import::ModDestinationKind>,
    use_extra_mods_dir: Option<bool>,
) -> Reply<mod_import::LocalModPreview> {
    let base = state.base.clone();
    let dest_kind = destination_kind.unwrap_or_else(|| {
        if use_extra_mods_dir.unwrap_or(false) {
            mod_import::ModDestinationKind::Extra
        } else {
            mod_import::ModDestinationKind::Default
        }
    });
    tauri::async_runtime::spawn_blocking(move || {
        let (_cfg, trusted_dst) = resolve_trusted_mod_destination(&base, dest_kind)?;
        mod_import::preview_local_mod_into(&source_path, &trusted_dst, dest_kind)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_uninstall_local_mod(
    state: State<'_, Launcher>,
    target_path: String,
    folder_kind: mod_import::ModDestinationKind,
    confirmed: bool,
) -> Reply<mod_import::LocalModUninstallResult> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (_op, _settings) = begin_operation(&state, "Another launcher operation is in progress")?;
        if state.runner.busy() {
            return Err("Close the game before uninstalling mods.".into());
        }
        if updater::busy() {
            return Err("Wait for the active update to finish before uninstalling mods.".into());
        }
        let (cfg, trusted_root) = resolve_trusted_mod_destination(&state.base, folder_kind)?;
        let candidate = PathBuf::from(target_path.trim());
        // Bind uninstall strictly to an exact live entry returned by mods::list(&cfg).
        let listing = mods::list(&cfg);
        let matched = match folder_kind {
            mod_import::ModDestinationKind::Default | mod_import::ModDestinationKind::Extra => {
                listing.mods.iter().any(|m| m.path == candidate)
            }
            mod_import::ModDestinationKind::VisePlugin => listing
                .vise
                .as_ref()
                .is_some_and(|v| v.plugins.iter().any(|p| p.path == candidate)),
            mod_import::ModDestinationKind::ViseScript => listing
                .vise
                .as_ref()
                .is_some_and(|v| v.scripts.iter().any(|s| s.path == candidate)),
        };
        if !matched {
            return Err("Selected mod entry no longer exists in that loader directory. Refresh and try again.".into());
        }
        mod_import::uninstall_exact_mod_file(&trusted_root, &candidate, folder_kind, confirmed)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_read_session_telemetry(state: State<'_, Launcher>) -> Reply<telemetry::SessionTelemetrySnapshot> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let logs = base.join("logs");
        Ok(telemetry::read_latest_from_dir(&logs))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_get_runtime_prefs(state: State<'_, Launcher>) -> Reply<ExjinRuntimePrefs> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || Ok(load_runtime_prefs(&base)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_set_runtime_prefs(
    state: State<'_, Launcher>,
    prefs: ExjinRuntimePrefs,
) -> Reply<ExjinRuntimePrefs> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let clean = sanitize_prefs(prefs);
        let bytes = serde_json::to_vec_pretty(&clean).map_err(|e| e.to_string())?;
        settings::atomic_write(&base.join(PREFS_FILE), &bytes).map_err(|e| e.to_string())?;
        Ok(clean)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_export_diagnostics_bundle(
    app: AppHandle,
    suggested_name: String,
    content: String,
) -> Reply<bool> {
    use tauri_plugin_dialog::DialogExt;

    if content.len() > 8 * 1024 * 1024 {
        return Err("Diagnostic export exceeds 8 MiB safety limit.".into());
    }
    let clean_name = suggested_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect::<String>();
    let file_name = if clean_name.is_empty() {
        "exjin-diagnostics.md".to_owned()
    } else {
        clean_name
    };
    let redacted = if file_name.to_ascii_lowercase().ends_with(".json") {
        telemetry::redact_diagnostics_json(&content)?
    } else {
        telemetry::redact_text(&content)
    };

    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("Diagnostics", &["md", "json", "txt"])
            .set_file_name(&file_name)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|e| e.to_string())?;
        settings::atomic_write(&path, redacted.as_bytes()).map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn exjin_update_policy() -> update_policy::UpdatePolicySnapshot {
    update_policy::snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_prefs_default_off_and_sanitize_inputs() {
        let def = ExjinRuntimePrefs::default();
        assert!(!def.telemetry_enabled);
        assert_eq!(def.adaptive_policy, "off");
        assert_eq!(def.telemetry_window, 300);
        assert_eq!(def.translation_mode, "inherit");
        assert_eq!(def.pc_heap_mb, "auto");
        assert_eq!(def.frame_pacing_mode, "default");
        assert_eq!(def.stream_policy, "baseline");
        assert!(!def.gpu_timestamps);
        assert_eq!(def.weather_mode, "dynamic");
        assert_eq!(def.time_mode, "auto");
        assert!((def.time_hour - 12.0).abs() < 1e-4);
        assert!(!def.time_freeze);

        let weird = sanitize_prefs(ExjinRuntimePrefs {
            telemetry_enabled: true,
            adaptive_policy: "UNKNOWN_MODE".into(),
            telemetry_window: 5,
            translation_mode: "unrecognized".into(),
            pc_heap_mb: "16".into(),
            frame_pacing_mode: "bogus".into(),
            stream_policy: "bogus".into(),
            gpu_timestamps: false,
            weather_mode: "sunny".into(),
            time_mode: "bogus".into(),
            time_hour: 99.0,
            time_freeze: true,
        });
        assert_eq!(weird.adaptive_policy, "off");
        assert_eq!(weird.translation_mode, "inherit");
        assert_eq!(weird.pc_heap_mb, "auto");
        assert_eq!(weird.frame_pacing_mode, "default");
        assert_eq!(weird.stream_policy, "baseline");
        assert!(!weird.gpu_timestamps);
        assert_eq!(weird.weather_mode, "clear");
        assert_eq!(weird.time_mode, "auto");
        assert!((weird.time_hour - 23.999).abs() < 1e-3);
        assert!(weird.time_freeze);
        assert_eq!(weird.telemetry_window, MIN_TELEMETRY_WINDOW);
        assert_eq!(sanitize_prefs(ExjinRuntimePrefs { adaptive_policy: "advisory".into(), ..def.clone() }).adaptive_policy, "observe");
        assert_eq!(sanitize_prefs(ExjinRuntimePrefs { adaptive_policy: "experimental".into(), ..def }).adaptive_policy, "experimental");
    }

    #[test]
    fn environment_startup_prefs_inject_and_clear_stale_values() {
        let dir = tempfile::tempdir().unwrap();
        let env_val = |cmd: &std::process::Command, key: &str| {
            cmd.get_envs()
                .find(|(k, _)| *k == std::ffi::OsStr::new(key))
                .map(|(_, v)| v.and_then(|s| s.to_str()).map(ToOwned::to_owned))
        };
        let active = ExjinRuntimePrefs {
            weather_mode: "rain".into(),
            time_mode: "custom".into(),
            time_hour: 18.5,
            time_freeze: true,
            ..ExjinRuntimePrefs::default()
        };
        std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&active).unwrap()).unwrap();
        let mut cmd = std::process::Command::new("unused-test-command");
        apply_runtime_prefs_env(&mut cmd, dir.path());
        assert_eq!(env_val(&cmd, "EXJIN_WEATHER"), Some(Some("rain".to_owned())));
        assert_eq!(env_val(&cmd, "EXJIN_TIME"), Some(Some("custom".to_owned())));
        assert_eq!(env_val(&cmd, "EXJIN_TIME_HOUR"), Some(Some("18.500".to_owned())));
        assert_eq!(env_val(&cmd, "EXJIN_TIME_FREEZE"), Some(Some("1".to_owned())));

        let near_midnight = ExjinRuntimePrefs { time_hour: 23.999, ..active };
        std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&near_midnight).unwrap()).unwrap();
        let mut midnight_cmd = std::process::Command::new("unused-test-command");
        apply_runtime_prefs_env(&mut midnight_cmd, dir.path());
        assert_eq!(env_val(&midnight_cmd, "EXJIN_TIME_HOUR"), Some(Some("23.999".to_owned())));

        // Restoring defaults must remove stale inherited env vars.
        let def = ExjinRuntimePrefs::default();
        std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&def).unwrap()).unwrap();
        let mut cmd2 = std::process::Command::new("unused-test-command");
        cmd2.env("EXJIN_WEATHER", "storm").env("EXJIN_TIME", "night").env("EXJIN_TIME_HOUR", "22").env("EXJIN_TIME_FREEZE", "1");
        apply_runtime_prefs_env(&mut cmd2, dir.path());
        assert_eq!(env_val(&cmd2, "EXJIN_WEATHER"), Some(None));
        assert_eq!(env_val(&cmd2, "EXJIN_TIME"), Some(None));
        assert_eq!(env_val(&cmd2, "EXJIN_TIME_HOUR"), Some(None));
        assert_eq!(env_val(&cmd2, "EXJIN_TIME_FREEZE"), Some(None));
    }

    #[test]
    fn translation_choice_defaults_to_inherit_and_only_sets_known_values() {
        let old: ExjinRuntimePrefs = serde_json::from_str(
            r#"{"telemetryEnabled":true,"adaptivePolicy":"observe","telemetryWindow":300}"#,
        ).unwrap();
        assert_eq!(old.translation_mode, "inherit");
        assert_eq!(old.pc_heap_mb, "auto");
        assert_eq!(old.frame_pacing_mode, "default");
        assert_eq!(old.stream_policy, "baseline");
        assert!(!old.gpu_timestamps);
        let explicit: ExjinRuntimePrefs = serde_json::from_str(r#"{"telemetryEnabled":true,"adaptivePolicy":"observe","telemetryWindow":300,"gpuTimestamps":true}"#).unwrap();
        assert!(explicit.gpu_timestamps);
        let dir = tempfile::tempdir().unwrap();
        for (choice, expected) in [
            ("inherit", None),
            ("direct", Some("0")),
            (" DEFERRED ", Some("1")),
            ("auto", Some("auto")),
            ("invalid", None),
        ] {
            let prefs = ExjinRuntimePrefs {
                translation_mode: choice.into(),
                ..ExjinRuntimePrefs::default()
            };
            std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&prefs).unwrap()).unwrap();
            let mut cmd = std::process::Command::new("unused-test-command");
            apply_runtime_prefs_env(&mut cmd, dir.path());
            let actual = cmd.get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new("LARP_DEFER_LISTS"))
                .and_then(|(_, value)| value)
                .and_then(|value| value.to_str());
            assert_eq!(actual, expected, "{choice}");
        }
        for (heap, expected) in [
            ("auto", None),
            ("32", Some("32")),
            ("64", Some("64")),
            ("128", Some("128")),
            ("99", None),
        ] {
            let prefs = ExjinRuntimePrefs {
                pc_heap_mb: heap.into(),
                ..ExjinRuntimePrefs::default()
            };
            std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&prefs).unwrap()).unwrap();
            let mut cmd = std::process::Command::new("unused-test-command");
            apply_runtime_prefs_env(&mut cmd, dir.path());
            let actual = cmd.get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new("EXJIN_PC_HEAP_MB"))
                .and_then(|(_, value)| value)
                .and_then(|value| value.to_str());
            assert_eq!(actual, expected, "heap={heap}");
        }
        for (fp, expected) in [
            ("default", None),
            ("balanced", Some("balanced")),
            ("low-latency", Some("low_latency")),
            ("low_latency", Some("low_latency")),
            ("adaptive", Some("adaptive")),
            ("unknown", None),
        ] {
            let prefs = ExjinRuntimePrefs {
                frame_pacing_mode: fp.into(),
                ..ExjinRuntimePrefs::default()
            };
            std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&prefs).unwrap()).unwrap();
            let mut cmd = std::process::Command::new("unused-test-command");
            apply_runtime_prefs_env(&mut cmd, dir.path());
            let actual = cmd.get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new("EXJIN_FRAME_PACING_MODE"))
                .and_then(|(_, value)| value)
                .and_then(|value| value.to_str());
            assert_eq!(actual, expected, "frame_pacing_mode={fp}");
        }
        for (sp, expected) in [
            ("baseline", None),
            ("deadline", Some("deadline")),
            (" DEADLINE ", Some("deadline")),
            ("exjin", Some("deadline")),
            ("1", Some("deadline")),
            ("unknown", None),
        ] {
            let prefs = ExjinRuntimePrefs {
                stream_policy: sp.into(),
                ..ExjinRuntimePrefs::default()
            };
            std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&prefs).unwrap()).unwrap();
            let mut cmd = std::process::Command::new("unused-test-command");
            apply_runtime_prefs_env(&mut cmd, dir.path());
            let actual = cmd.get_envs()
                .find(|(key, _)| *key == std::ffi::OsStr::new("EXJIN_STREAM_POLICY"))
                .and_then(|(_, value)| value)
                .and_then(|value| value.to_str());
            assert_eq!(actual, expected, "stream_policy={sp}");
        }
    }

    #[test]
    fn independent_mode_and_telemetry_env_injection_clears_legacy_flag() {
        let dir = tempfile::tempdir().unwrap();
        let env_val = |cmd: &std::process::Command, key: &str| {
            cmd.get_envs()
                .find(|(k, _)| *k == std::ffi::OsStr::new(key))
                .map(|(_, v)| v.and_then(|s| s.to_str()).map(ToOwned::to_owned))
        };
        for mode in ["off", "observe", "experimental"] {
            for tel in [false, true] {
                for ts in [false, true] {
                    let prefs = ExjinRuntimePrefs {
                        adaptive_policy: mode.into(),
                        telemetry_enabled: tel,
                        gpu_timestamps: ts,
                        ..ExjinRuntimePrefs::default()
                    };
                    std::fs::write(dir.path().join(PREFS_FILE), serde_json::to_vec(&prefs).unwrap()).unwrap();
                    let mut cmd = std::process::Command::new("unused-test-command");
                    cmd.env("EXJIN_ADAPTIVE_POLICY", "advisory");
                    apply_runtime_prefs_env(&mut cmd, dir.path());
                    assert_eq!(env_val(&cmd, "EXJIN_MODE"), Some(Some(mode.to_owned())));
                    assert_eq!(env_val(&cmd, "EXJIN_TELEMETRY"), Some(Some(if tel { "1" } else { "0" }.to_owned())));
                    assert_eq!(env_val(&cmd, "EXJIN_GPU_TIMESTAMPS"), Some(Some(if tel && ts { "1" } else { "0" }.to_owned())));
                    assert_eq!(env_val(&cmd, "EXJIN_ADAPTIVE_POLICY"), Some(None), "legacy flag must be cleared");
                }
            }
        }
    }

    #[test]
    fn effective_controller_authority_matches_mk_v0115_independent_contract() {
        let base = ExjinRuntimePrefs::default();
        assert_eq!(effective_controller_authority(&base), "off");
        assert!(!effective_telemetry_active(&base));
        let tel_only = ExjinRuntimePrefs { telemetry_enabled: true, ..base.clone() };
        assert_eq!(effective_controller_authority(&tel_only), "off");
        assert!(effective_telemetry_active(&tel_only));
        assert_eq!(
            effective_controller_authority(&ExjinRuntimePrefs { adaptive_policy: "observe".into(), ..base.clone() }),
            "observe"
        );
        assert_eq!(
            effective_controller_authority(&ExjinRuntimePrefs { adaptive_policy: "advisory".into(), ..base.clone() }),
            "observe"
        );
        let exp_silent = ExjinRuntimePrefs { adaptive_policy: "experimental".into(), telemetry_enabled: false, ..base.clone() };
        assert_eq!(effective_controller_authority(&exp_silent), "experimental");
        assert!(!effective_telemetry_active(&exp_silent));
        assert_eq!(
            effective_controller_authority(&ExjinRuntimePrefs { telemetry_enabled: true, adaptive_policy: "experimental".into(), ..base }),
            "experimental"
        );
    }
}
