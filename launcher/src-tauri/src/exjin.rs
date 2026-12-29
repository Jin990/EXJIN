// SPDX-License-Identifier: GPL-3.0-or-later
//! EXJIN original native launcher backend subsystems (Antigravity_FK, v0.1.10).
//!
//! Exposes Tauri IPC commands backed by real native Rust logic without
//! loosening `capabilities/main.json` or duplicating MK's `crates/larp-gpu` code.

pub mod advisor;
pub mod cache;
pub mod mod_import;
pub mod telemetry;
pub mod update_policy;

use tauri::{AppHandle, State};

use crate::{begin_operation, config::Config, hardware, settings, Launcher, Reply};

#[tauri::command]
pub async fn exjin_system_snapshot(config: Config) -> Reply<advisor::SystemAdvisorSnapshot> {
    tauri::async_runtime::spawn_blocking(move || {
        let hw = hardware::detect();
        let dedicated = hw.vram_bytes.map(|b| b as u64);
        let (tier_hint, evidence) = advisor::classify_tier(dedicated);
        let cache_dir = config.paths.cache_dir.clone();
        let game_dir = config.paths.game_dir.clone();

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
            cache_storage: advisor::detect_storage(&cache_dir),
            game_storage: advisor::detect_storage(&game_dir),
            tier_hint,
            evidence,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_scan_caches(config: Config) -> Reply<cache::CacheScanReport> {
    tauri::async_runtime::spawn_blocking(move || {
        Ok(cache::scan_cache_dir(&config.paths.cache_dir))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn exjin_clean_caches(
    state: State<'_, Launcher>,
    config: Config,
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
        cache::clean_selected(&config.paths.cache_dir, &bucket_ids, confirmed, allow_compatible)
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
        mod_import::import_local_mod(&request)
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
    let redacted = telemetry::redact_text(&content);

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
