// SPDX-License-Identifier: GPL-3.0-or-later
//! Native authorized local mod importer & manager (Antigravity_FK, v0.1.10–v0.1.13).
//!
//! Security guarantees:
//! - Destination directory is resolved strictly by the backend from validated
//!   configuration (`Config::load` / `mods::list`), never from arbitrary frontend paths.
//! - Rejects `..` traversal, drive/root escapes, control chars, reserved Windows
//!   device names (including `COM¹`–`COM³` / `LPT¹`–`LPT³`), and symlinks /
//!   Windows junctions / reparse points on source, destination, **and all existing ancestors**.
//! - Re-runs full security and ZIP archive validation inside the Rust backend during
//!   actual import (never trusting frontend preview alone).
//! - Binds installation consent strictly to the exact previewed file (`preview_sha256`,
//!   `preview_size_bytes`, `destination_kind`); rejects if the source changed after preview.
//! - Detects case-insensitive collisions inside ZIP archives and destination directories.
//! - Uses bounded extraction, exclusive CSPRNG `NamedTempFile::new_in`, atomic commits
//!   (`persist_noclobber` / `persist`), and best-effort rollback of newly created scripts on failure; archive overwrites are refused.
//! - Routes `.luau` scripts strictly to VISE's actual `scripts_dir` loader folder.
//! - Marks mixed, native-executable, or unknown ZIP layouts as `stored-only`.
//! - Binds uninstall strictly to a live backend-verified `target_path` and `folder_kind`
//!   (handling disabled `.disabled` native files and `.disabled/<name>` VISE items safely).

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::cache::{is_link, validate_safe_absolute_dir};

pub const MAX_MOD_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 512;
const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: u64 = 100;
const ALLOWED_EXTS: &[&str] = &["dll", "asi", "luau", "zip"];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModDestinationKind {
    Default,
    Extra,
    VisePlugin,
    ViseScript,
}

impl ModDestinationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Extra => "extra",
            Self::VisePlugin => "vise-plugin",
            Self::ViseScript => "vise-script",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportRequest {
    pub source_path: String,
    #[serde(default = "default_dest_kind")]
    pub destination_kind: ModDestinationKind,
    /// Legacy alias retained for backward compatibility when `destinationKind` is omitted.
    #[serde(default)]
    pub use_extra_mods_dir: bool,
    /// Exact SHA-256 captured during the mandatory security preview.
    pub preview_sha256: Option<String>,
    /// Exact byte size captured during the mandatory security preview.
    pub preview_size_bytes: Option<u64>,
    /// Exact destination captured during preview (must match `destination_kind`).
    pub preview_destination_kind: Option<ModDestinationKind>,
    pub expected_sha256: Option<String>,
    pub user_confirmed: bool,
    pub overwrite_confirmed: bool,
}

fn default_dest_kind() -> ModDestinationKind {
    ModDestinationKind::Default
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportResult {
    pub installed_path: String,
    pub file_name: String,
    pub mod_kind: &'static str,
    pub destination_kind: ModDestinationKind,
    pub install_mode: &'static str,
    pub installed_files: Vec<String>,
    pub size_bytes: u64,
    pub sha256: String,
    pub executable: bool,
    pub scripted: bool,
    pub auto_executed: bool,
    pub activation_note: &'static str,
    pub conflict_overwritten: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModPreview {
    pub file_name: String,
    pub mod_kind: &'static str,
    pub destination_kind: ModDestinationKind,
    pub install_mode: &'static str,
    pub size_bytes: u64,
    pub sha256: String,
    pub executable: bool,
    pub scripted: bool,
    pub conflict_exists: bool,
    pub archive_safe: bool,
    pub archive_layout: &'static str,
    pub archive_entry_count: usize,
    pub archive_uncompressed_bytes: u64,
    pub archive_executables: Vec<String>,
    pub archive_scripts: Vec<String>,
    pub manifest_json: Option<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModUninstallResult {
    pub removed_path: String,
    pub file_name: String,
    pub folder_kind: ModDestinationKind,
}

pub fn is_safe_filename(name: &str) -> bool {
    if name.is_empty() || name != name.trim() || name.ends_with(['.', ' ']) {
        return false;
    }
    if name.contains("..") || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return false;
    }
    if name.chars().any(char::is_control) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = stem.strip_prefix(prefix) {
            if matches!(
                rest,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            ) {
                return false;
            }
        }
    }
    true
}

fn is_safe_archive_path(raw: &str) -> bool {
    let norm = raw.replace('\\', "/");
    if norm.is_empty() || norm.starts_with('/') || norm.chars().any(char::is_control) {
        return false;
    }
    let bytes = norm.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    for part in norm.split('/').filter(|p| !p.is_empty()) {
        if part == ".." || !is_safe_filename(part) {
            return false;
        }
    }
    true
}

fn allowed_extension(name: &str) -> Option<String> {
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    ALLOWED_EXTS.contains(&ext.as_str()).then_some(ext)
}

fn validate_source_file(src: &Path) -> Result<String, String> {
    if !src.is_absolute() {
        return Err("Source file path must be absolute.".into());
    }
    if src.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Source file path must not contain parent traversal ('..').".into());
    }
    for ancestor in src.ancestors().skip(1) {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if is_link(&meta) => {
                return Err(format!(
                    "Refusing symlink, junction, or reparse point in source path: {}",
                    ancestor.display()
                ));
            }
            Ok(_) => {}
            Err(err) => return Err(format!("Cannot inspect source ancestor {}: {err}", ancestor.display())),
        }
    }
    let src_meta = fs::symlink_metadata(src)
        .map_err(|e| format!("Cannot inspect source mod file: {e}"))?;
    if is_link(&src_meta) {
        return Err("Symlinks, junctions, and reparse points are rejected for security.".into());
    }
    if !src_meta.is_file() {
        return Err("Selected mod source must be a regular file.".into());
    }
    if src_meta.len() == 0 || src_meta.len() > MAX_MOD_BYTES {
        return Err("Mod file must be between 1 byte and 128 MiB.".into());
    }
    let file_name = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid mod filename.".to_owned())?
        .to_owned();
    if !is_safe_filename(&file_name) {
        return Err("Mod filename contains unsafe characters or a reserved Windows name.".into());
    }
    Ok(file_name)
}

fn check_destination_compatibility(ext: &str, dest_kind: ModDestinationKind) -> Result<(), String> {
    match (ext, dest_kind) {
        ("luau", ModDestinationKind::ViseScript) => Ok(()),
        ("luau", _) => Err(
            "Luau scripts (.luau) must be installed into the VISE scripts directory (not native mods/).".into()
        ),
        ("dll", ModDestinationKind::ViseScript | ModDestinationKind::VisePlugin) => Err(
            "Native .dll mods must be installed into the default or extra native mods/ directory.".into()
        ),
        ("asi", ModDestinationKind::ViseScript) => Err(
            "Native .asi plugins cannot be placed in the VISE scripts directory.".into()
        ),
        ("zip", ModDestinationKind::VisePlugin) => Err(
            "ZIP archives cannot be installed directly into the VISE plugins directory.".into()
        ),
        _ => Ok(()),
    }
}

fn is_doc_or_manifest(lower: &str) -> bool {
    let base = lower.rsplit('/').next().unwrap_or(lower);
    matches!(
        base,
        "exjin-mod.json" | "readme.md" | "readme.txt" | "license" | "license.txt" | "license.md"
    )
}

fn script_target_filename(norm_path: &str) -> Option<String> {
    let trimmed = norm_path.trim_start_matches("./");
    let rel = trimmed
        .strip_prefix("scripts/")
        .or_else(|| trimmed.strip_prefix("Scripts/"))
        .unwrap_or(trimmed);
    if rel.contains('/') || !rel.to_ascii_lowercase().ends_with(".luau") {
        return None;
    }
    is_safe_filename(rel).then(|| rel.to_owned())
}

fn has_case_insensitive_file(dir: &Path, target_name: &str) -> bool {
    let lower = target_name.to_ascii_lowercase();
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries
        .flatten()
        .any(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == lower)
}

struct ZipScanSummary {
    safe: bool,
    layout: &'static str,
    entry_count: usize,
    uncompressed_bytes: u64,
    executables: Vec<String>,
    scripts: Vec<String>,
    manifest_json: Option<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
}

fn scan_zip_archive(zfile: impl Read + Seek, dest_kind: ModDestinationKind) -> Result<ZipScanSummary, String> {
    let mut archive = zip::ZipArchive::new(zfile)
        .map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let entry_count = archive.len();
    let mut safe = true;
    let mut uncompressed_bytes = 0u64;
    let mut executables = Vec::new();
    let mut scripts = Vec::new();
    let mut manifest_json = None;
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut all_payloads_are_vise_scripts = true;
    let mut seen_script_names = HashSet::new();
    let mut payload_count = 0usize;

    if entry_count > MAX_ARCHIVE_ENTRIES {
        safe = false;
        errors.push(format!("Archive has {entry_count} entries (limit {MAX_ARCHIVE_ENTRIES})."));
    }

    let inspect_limit = entry_count.min(MAX_ARCHIVE_ENTRIES);
    for i in 0..inspect_limit {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading archive entry {i}: {e}"))?;
        let raw_name = entry.name().to_owned();
        if entry.encrypted() {
            safe = false;
            errors.push(format!("Encrypted archive entry \"{raw_name}\" is rejected."));
            continue;
        }
        if entry.unix_mode().is_some_and(|m| (m & 0o170000) == 0o120000) {
            safe = false;
            errors.push(format!("Symlink archive entry \"{raw_name}\" is rejected."));
            continue;
        }
        if !is_safe_archive_path(&raw_name) {
            safe = false;
            errors.push(format!("Unsafe archive entry path \"{raw_name}\" is rejected."));
            continue;
        }
        let norm = raw_name.replace('\\', "/");
        if entry.is_dir() || norm.ends_with('/') {
            continue;
        }
        let lower = norm.to_ascii_lowercase();
        if !seen_paths.insert(lower.clone()) {
            safe = false;
            errors.push(format!("Duplicate or case-colliding archive entry \"{raw_name}\" is rejected."));
            continue;
        }
        let uncomp = entry.size();
        let comp = entry.compressed_size();
        uncompressed_bytes = uncompressed_bytes.saturating_add(uncomp);
        if comp > 0 && uncomp / comp > MAX_COMPRESSION_RATIO && uncomp > 1024 * 1024 {
            safe = false;
            errors.push(format!("Archive entry \"{raw_name}\" exceeds compression ratio safety cap."));
        }
        if uncompressed_bytes > MAX_ARCHIVE_UNCOMPRESSED_BYTES {
            safe = false;
            errors.push("Archive exceeds 256 MiB uncompressed safety cap.".to_owned());
            break;
        }
        if lower.ends_with(".dll") || lower.ends_with(".asi") || lower.ends_with(".exe")
            || lower.ends_with(".bat") || lower.ends_with(".cmd") || lower.ends_with(".ps1")
        {
            executables.push(norm.clone());
            all_payloads_are_vise_scripts = false;
            payload_count += 1;
        } else if lower.ends_with(".luau") {
            scripts.push(norm.clone());
            payload_count += 1;
            match script_target_filename(&norm) {
                Some(name) if !seen_script_names.insert(name.to_ascii_lowercase()) => {
                    safe = false;
                    errors.push(format!("Duplicate script filename \"{name}\" inside archive."));
                }
                Some(_) => {}
                None => all_payloads_are_vise_scripts = false,
            }
        } else if !is_doc_or_manifest(&lower) {
            all_payloads_are_vise_scripts = false;
            payload_count += 1;
        }

        if manifest_json.is_none()
            && (lower == "exjin-mod.json" || lower.ends_with("/exjin-mod.json"))
            && uncomp <= 64 * 1024
        {
            let mut text = String::new();
            if entry.take(64 * 1024).read_to_string(&mut text).is_ok() {
                manifest_json = Some(text);
            }
        }
    }

    if !executables.is_empty() {
        warnings.push(format!(
            "Archive contains {} executable/native file(s): {}. Never auto-executed.",
            executables.len(),
            executables.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
        ));
    }

    let layout = if payload_count > 0 && all_payloads_are_vise_scripts && dest_kind == ModDestinationKind::ViseScript {
        "vise-scripts"
    } else {
        "stored-only"
    };

    if layout == "vise-scripts" {
        warnings.push("Script archive installs only new files. Existing scripts must be removed explicitly before replacement.".to_owned());
    }
    if layout == "stored-only" {
        warnings.push(
            "Unsupported or mixed archive layout for automatic loader installation — archive will be stored only (not activated).".to_owned()
        );
    }

    Ok(ZipScanSummary {
        safe,
        layout,
        entry_count,
        uncompressed_bytes,
        executables,
        scripts,
        manifest_json,
        warnings,
        errors,
    })
}

/// Read-only inspection of a local mod candidate bound to a validated backend destination.
pub fn preview_local_mod_into(
    source_path: &str,
    trusted_dst_dir: &Path,
    dest_kind: ModDestinationKind,
) -> Result<LocalModPreview, String> {
    let src = Path::new(source_path.trim());
    let file_name = validate_source_file(src)?;
    let ext = allowed_extension(&file_name)
        .ok_or_else(|| "Unsupported mod extension. Allowed: .dll, .asi, .luau, .zip.".to_owned())?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if let Err(e) = check_destination_compatibility(&ext, dest_kind) {
        errors.push(e);
    }

    let executable = matches!(ext.as_str(), "dll" | "asi");
    let scripted = ext == "luau";
    let mod_kind = if executable {
        "executable"
    } else if scripted {
        "script"
    } else {
        "archive"
    };

    let mut file = File::open(src).map_err(|e| format!("Cannot open source mod: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size_bytes = 0u64;
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("Failed reading mod: {e}"))?;
        if n == 0 {
            break;
        }
        size_bytes = size_bytes.saturating_add(n as u64);
        if size_bytes > MAX_MOD_BYTES {
            return Err("File grew past 128 MiB safety cap.".into());
        }
        hasher.update(&buf[..n]);
    }
    let sha256 = format!("{:x}", hasher.finalize());

    let conflict_exists = trusted_dst_dir.exists() && has_case_insensitive_file(trusted_dst_dir, &file_name);
    if executable {
        warnings.push("Native binary mod (.dll/.asi) runs with full game permissions. Only import files you trust.".to_owned());
    } else if scripted {
        warnings.push("Luau script installs into VISE scripts_dir and requires VISE + vise-luau.asi.".to_owned());
    }
    if conflict_exists {
        warnings.push(format!("A file matching \"{file_name}\" already exists in {}.", dest_kind.as_str()));
    }

    let mut archive_safe = true;
    let mut archive_layout: &'static str = "single-file";
    let mut archive_entry_count = 0usize;
    let mut archive_uncompressed_bytes = 0u64;
    let mut archive_executables = Vec::new();
    let mut archive_scripts = Vec::new();
    let mut manifest_json = None;

    if ext == "zip" {
        file.seek(SeekFrom::Start(0)).map_err(|e| format!("Cannot rewind archive: {e}"))?;
        let zip_scan = scan_zip_archive(&mut file, dest_kind)?;
        archive_safe = zip_scan.safe;
        archive_layout = zip_scan.layout;
        archive_entry_count = zip_scan.entry_count;
        archive_uncompressed_bytes = zip_scan.uncompressed_bytes;
        archive_executables = zip_scan.executables;
        archive_scripts = zip_scan.scripts;
        manifest_json = zip_scan.manifest_json;
        warnings.extend(zip_scan.warnings);
        errors.extend(zip_scan.errors);
    }

    let install_mode = if ext == "zip" { archive_layout } else { "installed" };

    Ok(LocalModPreview {
        file_name,
        mod_kind,
        destination_kind: dest_kind,
        install_mode,
        size_bytes,
        sha256,
        executable,
        scripted,
        conflict_exists,
        archive_safe,
        archive_layout,
        archive_entry_count,
        archive_uncompressed_bytes,
        archive_executables,
        archive_scripts,
        manifest_json,
        warnings,
        errors,
    })
}

fn extract_vise_scripts_transactional(
    zfile: impl Read + Seek,
    canon_dst: &Path,
) -> Result<Vec<String>, String> {
    let mut archive = zip::ZipArchive::new(zfile).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let mut staged: Vec<(PathBuf, NamedTempFile, String)> = Vec::new();
    let mut seen_targets: HashSet<String> = HashSet::new();
    let mut total_bytes = 0u64;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Archive read failed: {e}"))?;
        let raw_name = entry.name().to_owned();
        let norm = raw_name.replace('\\', "/");
        if entry.is_dir() || norm.ends_with('/') {
            continue;
        }
        let lower = norm.to_ascii_lowercase();
        if is_doc_or_manifest(&lower) {
            continue;
        }
        let target_name = script_target_filename(&norm)
            .ok_or_else(|| format!("Archive entry \"{raw_name}\" does not fit verified VISE scripts layout."))?;
        if !seen_targets.insert(target_name.to_ascii_lowercase()) {
            return Err(format!("Duplicate script filename \"{target_name}\" inside archive."));
        }
        let dest_path = canon_dst.join(&target_name);
        if dest_path.parent() != Some(canon_dst) {
            return Err("Extracted script path escaped VISE scripts directory.".into());
        }
        if fs::symlink_metadata(&dest_path).is_ok() || has_case_insensitive_file(canon_dst, &target_name) {
            return Err(format!("Script \"{target_name}\" already exists; archive replacement is not supported. Remove the conflict explicitly first."));
        }

        let declared = entry.size();
        total_bytes = total_bytes.saturating_add(declared);
        if declared > MAX_MOD_BYTES || total_bytes > MAX_ARCHIVE_UNCOMPRESSED_BYTES {
            return Err("Archive extraction exceeded bounded size limit.".into());
        }
        let mut tmp = NamedTempFile::new_in(canon_dst)
            .map_err(|e| format!("Cannot stage script file: {e}"))?;
        let mut bytes = Vec::with_capacity((declared as usize).min(4 * 1024 * 1024));
        entry
            .by_ref()
            .take(declared.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Failed extracting \"{target_name}\": {e}"))?;
        if bytes.len() as u64 != declared {
            return Err(format!("Archive entry \"{target_name}\" size mismatch."));
        }
        tmp.write_all(&bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| format!("Failed flushing staged script \"{target_name}\": {e}"))?;
        staged.push((dest_path, tmp, target_name));
    }

    if staged.is_empty() {
        return Err("No valid .luau scripts found in archive.".into());
    }

    validate_safe_absolute_dir(canon_dst, true)?;
    let mut installed = Vec::new();
    for (dest_path, tmp, target_name) in staged {
        let res = tmp.persist_noclobber(&dest_path);
        match res {
            Ok(_) => installed.push(target_name),
            Err(e) => {
                // Existing scripts are never overwritten. Roll back newly installed files.
                for name in &installed {
                    let _ = fs::remove_file(canon_dst.join(name));
                }
                return Err(format!("Transactional script install failed for \"{target_name}\": {}", e.error));
            }
        }
    }
    Ok(installed)
}

/// Validates and atomically installs an authorized local mod into a backend-resolved
/// `trusted_dst_dir`. Always re-runs full preview & archive checks in Rust and enforces
/// preview-bound SHA-256 / size / destination consent.
pub fn import_local_mod_into(
    req: &LocalModImportRequest,
    trusted_dst_dir: &Path,
) -> Result<LocalModImportResult, String> {
    let dest_kind = if req.destination_kind == ModDestinationKind::Default && req.use_extra_mods_dir {
        ModDestinationKind::Extra
    } else {
        req.destination_kind
    };
    if !req.user_confirmed {
        let lower = req.source_path.trim().to_ascii_lowercase();
        return Err(if lower.ends_with(".dll") || lower.ends_with(".asi") {
            "Explicit user consent is required before importing executable mods (.dll/.asi).".into()
        } else if lower.ends_with(".luau") {
            "Explicit user consent is required before importing scripted mods (.luau).".into()
        } else {
            "Explicit user consent bound to the security preview is required before importing.".into()
        });
    }

    // Require preview-bound metadata so source modification or destination swaps after preview are rejected.
    let preview_sha = req
        .preview_sha256
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Run the security preview before importing a mod.".to_owned())?
        .to_ascii_lowercase();
    let preview_size = req
        .preview_size_bytes
        .ok_or_else(|| "Security preview byte size is missing; re-run preview before importing.".to_owned())?;
    let preview_dest = req
        .preview_destination_kind
        .ok_or_else(|| "Security preview destination is missing; re-run preview before importing.".to_owned())?;
    if preview_dest != dest_kind {
        return Err("Destination changed after security preview; re-run preview and confirm again.".into());
    }

    // Re-run full Rust validation (including complete ZIP safety checks) on the live source file.
    let live = preview_local_mod_into(&req.source_path, trusted_dst_dir, dest_kind)?;
    if !live.errors.is_empty() || !live.archive_safe {
        return Err(live.errors.into_iter().next().unwrap_or_else(|| "Mod failed security validation.".into()));
    }
    if live.sha256 != preview_sha || live.size_bytes != preview_size {
        return Err("Source file changed after security preview; refusing to install. Re-run preview.".into());
    }
    if let Some(expected_raw) = req.expected_sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if expected_raw.len() != 64 || !expected_raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Expected SHA-256 hash is malformed.".into());
        }
        if live.sha256 != expected_raw.to_ascii_lowercase() {
            return Err("SHA-256 integrity verification failed — mod was not installed.".into());
        }
    }

    validate_safe_absolute_dir(trusted_dst_dir, false)?;
    if !trusted_dst_dir.exists() {
        fs::create_dir_all(trusted_dst_dir)
            .map_err(|e| format!("Cannot create mods folder: {e}"))?;
        validate_safe_absolute_dir(trusted_dst_dir, true)?;
    }
    let canon_dst = trusted_dst_dir
        .canonicalize()
        .map_err(|e| format!("Cannot resolve destination mods folder: {e}"))?;

    let final_dest = canon_dst.join(&live.file_name);
    if final_dest.parent() != Some(canon_dst.as_path()) {
        return Err("Destination path escaped mods folder.".into());
    }
    let mut conflict_overwritten = false;
    if let Ok(meta) = fs::symlink_metadata(&final_dest) {
        if is_link(&meta) {
            return Err("Refusing to overwrite a symlink or reparse point.".into());
        }
        if !meta.is_file() {
            return Err("Destination path already exists and is not a regular file.".into());
        }
        if !req.overwrite_confirmed {
            return Err(format!(
                "A mod named \"{}\" already exists. Confirm replacement to overwrite.",
                live.file_name
            ));
        }
        conflict_overwritten = true;
    } else if !req.overwrite_confirmed && has_case_insensitive_file(&canon_dst, &live.file_name) {
        return Err(format!(
            "A case-colliding mod matching \"{}\" already exists. Confirm replacement to overwrite.",
            live.file_name
        ));
    }

    let mut tmp = NamedTempFile::new_in(&canon_dst)
        .map_err(|e| format!("Cannot allocate exclusive temporary file: {e}"))?;
    let mut input = File::open(req.source_path.trim()).map_err(|e| format!("Cannot open source mod: {e}"))?;
    let copy_res: io::Result<(u64, String)> = (|| {
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > MAX_MOD_BYTES {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "File grew past 128 MiB cap"));
            }
            hasher.update(&buf[..n]);
            tmp.write_all(&buf[..n])?;
        }
        tmp.as_file().sync_all()?;
        Ok((total, format!("{:x}", hasher.finalize())))
    })();
    let (size_bytes, actual_sha) = copy_res.map_err(|e| format!("Failed staging mod: {e}"))?;
    if actual_sha != preview_sha || size_bytes != preview_size {
        return Err("Source file changed while copying; aborting atomic install.".into());
    }

    // The same exclusively staged file that matched the preview digest is scanned
    // and extracted; do not reopen the original source path.
    if live.mod_kind == "archive" {
        tmp.as_file_mut().seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let staged_scan = scan_zip_archive(tmp.as_file_mut(), dest_kind)?;
        if !staged_scan.safe || !staged_scan.errors.is_empty() || staged_scan.layout != live.archive_layout {
            return Err("Staged archive does not match the validated layout.".into());
        }
    }
    if live.mod_kind == "archive" && live.archive_layout == "vise-scripts" {
        tmp.as_file_mut().seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        let installed_files = extract_vise_scripts_transactional(tmp.as_file_mut(), &canon_dst)?;
        return Ok(LocalModImportResult {
            installed_path: canon_dst.display().to_string(),
            file_name: live.file_name,
            mod_kind: "archive",
            destination_kind: dest_kind,
            install_mode: "vise-scripts",
            installed_files,
            size_bytes: live.size_bytes,
            sha256: live.sha256,
            executable: false,
            scripted: true,
            auto_executed: false,
            activation_note: "Extracted Luau script(s) into VISE scripts_dir. Requires VISE and vise-luau.asi on next launch.",
            conflict_overwritten: false,
        });
    }

    validate_safe_absolute_dir(&canon_dst, true)?;
    if let Ok(meta) = fs::symlink_metadata(&final_dest) {
        if is_link(&meta) {
            return Err("Destination became a symlink/reparse point; aborting commit.".into());
        }
    }
    if req.overwrite_confirmed {
        tmp.persist(&final_dest)
            .map_err(|e| format!("Atomic mod replacement failed: {}", e.error))?;
    } else {
        tmp.persist_noclobber(&final_dest)
            .map_err(|e| format!("Atomic mod install failed (destination already exists or locked): {}", e.error))?;
    }

    let install_mode = if live.mod_kind == "archive" { "stored-only" } else { "installed" };
    let activation_note = if live.executable {
        "Installed inactive until next game launch. Verify Native mods is enabled."
    } else if live.scripted {
        "Installed into VISE scripts_dir. Requires VISE and vise-luau.asi on next launch."
    } else {
        "Stored only — unsupported archive layout was not extracted or activated."
    };

    Ok(LocalModImportResult {
        installed_path: final_dest.display().to_string(),
        file_name: live.file_name.clone(),
        mod_kind: live.mod_kind,
        destination_kind: dest_kind,
        install_mode,
        installed_files: vec![live.file_name],
        size_bytes,
        sha256: actual_sha,
        executable: live.executable,
        scripted: live.scripted,
        auto_executed: false,
        activation_note,
        conflict_overwritten,
    })
}

/// Removes an exact backend-verified regular mod file (handles both enabled files
/// and disabled `.disabled` native files or `.disabled/<name>` VISE items).
pub fn uninstall_exact_mod_file(
    expected_root_dir: &Path,
    target_path: &Path,
    folder_kind: ModDestinationKind,
    confirmed: bool,
) -> Result<LocalModUninstallResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before uninstalling a mod file.".into());
    }
    validate_safe_absolute_dir(expected_root_dir, true)?;
    let canon_root = expected_root_dir
        .canonicalize()
        .map_err(|e| format!("Cannot resolve mods directory: {e}"))?;
    if !target_path.is_absolute() || target_path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Invalid mod target path.".into());
    }
    let meta = fs::symlink_metadata(target_path)
        .map_err(|e| format!("Mod file not found: {e}"))?;
    if is_link(&meta) {
        return Err("Refusing to remove a symlink or reparse point.".into());
    }
    if !meta.is_file() {
        return Err("Only regular mod files can be uninstalled.".into());
    }
    let parent = target_path
        .parent()
        .ok_or_else(|| "Mod target path has no parent directory.".to_owned())?;
    validate_safe_absolute_dir(parent, true)?;
    let canon_parent = parent
        .canonicalize()
        .map_err(|e| format!("Cannot resolve mod parent directory: {e}"))?;
    let in_disabled_subdir = matches!(folder_kind, ModDestinationKind::VisePlugin | ModDestinationKind::ViseScript)
        && canon_parent.file_name().is_some_and(|n| n == ".disabled")
        && canon_parent.parent() == Some(canon_root.as_path());
    if canon_parent != canon_root && !in_disabled_subdir {
        return Err("Mod target path is outside the validated loader directory.".into());
    }
    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid mod filename.".to_owned())?
        .to_owned();
    let final_target = canon_parent.join(&file_name);
    fs::remove_file(&final_target).map_err(|e| format!("Failed removing mod file: {e}"))?;
    Ok(LocalModUninstallResult {
        removed_path: final_target.display().to_string(),
        file_name,
        folder_kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_preview_binding_source_change_archive_validation_and_vise_layout() {
        let base = std::env::temp_dir().join(format!("exjin-mod-v0113-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("mods")).unwrap();
        fs::create_dir_all(base.join("scripts")).unwrap();

        let src_asi = base.join("src/camera.asi");
        fs::write(&src_asi, b"payload-v1").unwrap();
        let preview = preview_local_mod_into(&src_asi.display().to_string(), &base.join("mods"), ModDestinationKind::Default).unwrap();

        // Import without preview must fail.
        let no_prev = LocalModImportRequest {
            source_path: src_asi.display().to_string(),
            destination_kind: ModDestinationKind::Default,
            use_extra_mods_dir: false,
            preview_sha256: None,
            preview_size_bytes: None,
            preview_destination_kind: None,
            expected_sha256: None,
            user_confirmed: true,
            overwrite_confirmed: false,
        };
        assert!(import_local_mod_into(&no_prev, &base.join("mods")).is_err());

        // Destination change after preview must fail.
        let bad_dest = LocalModImportRequest {
            preview_sha256: Some(preview.sha256.clone()),
            preview_size_bytes: Some(preview.size_bytes),
            preview_destination_kind: Some(ModDestinationKind::Extra),
            ..no_prev.clone()
        };
        assert!(import_local_mod_into(&bad_dest, &base.join("mods")).is_err());

        // Source modified after preview must fail.
        fs::write(&src_asi, b"payload-tampered").unwrap();
        let changed_src = LocalModImportRequest {
            preview_sha256: Some(preview.sha256.clone()),
            preview_size_bytes: Some(preview.size_bytes),
            preview_destination_kind: Some(ModDestinationKind::Default),
            ..no_prev.clone()
        };
        assert!(import_local_mod_into(&changed_src, &base.join("mods")).is_err());

        // Luau routed to native mods/ must fail.
        let src_luau = base.join("src/helper.luau");
        fs::write(&src_luau, b"return 1").unwrap();
        let bad_luau_prev = preview_local_mod_into(&src_luau.display().to_string(), &base.join("mods"), ModDestinationKind::Default).unwrap();
        assert!(!bad_luau_prev.errors.is_empty());

        // Verified VISE scripts ZIP extracts transactionally to scripts_dir.
        let ok_zip = base.join("src/scripts.zip");
        {
            let f = File::create(&ok_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("scripts/demo.luau", opts).unwrap();
            zw.write_all(b"print('ok')").unwrap();
            zw.finish().unwrap();
        }
        let zp = preview_local_mod_into(&ok_zip.display().to_string(), &base.join("scripts"), ModDestinationKind::ViseScript).unwrap();
        assert_eq!(zp.archive_layout, "vise-scripts");
        let zres = import_local_mod_into(
            &LocalModImportRequest {
                source_path: ok_zip.display().to_string(),
                destination_kind: ModDestinationKind::ViseScript,
                use_extra_mods_dir: false,
                preview_sha256: Some(zp.sha256),
                preview_size_bytes: Some(zp.size_bytes),
                preview_destination_kind: Some(ModDestinationKind::ViseScript),
                expected_sha256: None,
                user_confirmed: true,
                overwrite_confirmed: false,
            },
            &base.join("scripts"),
        ).unwrap();
        assert_eq!(zres.install_mode, "vise-scripts");
        assert!(base.join("scripts/demo.luau").exists());
        fs::write(base.join("scripts/demo.luau"), b"keep original").unwrap();
        let zp = preview_local_mod_into(&ok_zip.display().to_string(), &base.join("scripts"), ModDestinationKind::ViseScript).unwrap();
        let conflict = import_local_mod_into(
            &LocalModImportRequest {
                source_path: ok_zip.display().to_string(),
                destination_kind: ModDestinationKind::ViseScript,
                use_extra_mods_dir: false,
                preview_sha256: Some(zp.sha256),
                preview_size_bytes: Some(zp.size_bytes),
                preview_destination_kind: Some(ModDestinationKind::ViseScript),
                expected_sha256: None,
                user_confirmed: true,
                overwrite_confirmed: true,
            },
            &base.join("scripts"),
        );
        assert!(conflict.is_err());
        assert_eq!(fs::read(base.join("scripts/demo.luau")).unwrap(), b"keep original");


        // Unsafe ZIP rejected during ACTUAL import even if caller fabricates preview fields.
        let evil_zip = base.join("src/evil.zip");
        {
            let f = File::create(&evil_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.dll", opts).unwrap();
            zw.write_all(b"bad").unwrap();
            zw.finish().unwrap();
        }
        let evil_bytes = fs::read(&evil_zip).unwrap();
        assert!(import_local_mod_into(
            &LocalModImportRequest {
                source_path: evil_zip.display().to_string(),
                destination_kind: ModDestinationKind::Default,
                use_extra_mods_dir: false,
                preview_sha256: Some(format!("{:x}", Sha256::digest(&evil_bytes))),
                preview_size_bytes: Some(evil_bytes.len() as u64),
                preview_destination_kind: Some(ModDestinationKind::Default),
                expected_sha256: None,
                user_confirmed: true,
                overwrite_confirmed: false,
            },
            &base.join("mods"),
        ).is_err());

        // Disabled native mod (.disabled) & disabled VISE script (.disabled/<name>) uninstall cleanly.
        let disabled_native = base.join("mods/camera.asi.disabled");
        fs::write(&disabled_native, b"off").unwrap();
        uninstall_exact_mod_file(&base.join("mods"), &disabled_native, ModDestinationKind::Default, true).unwrap();
        assert!(!disabled_native.exists());

        fs::create_dir_all(base.join("scripts/.disabled")).unwrap();
        let disabled_script = base.join("scripts/.disabled/off.luau");
        fs::write(&disabled_script, b"off").unwrap();
        uninstall_exact_mod_file(&base.join("scripts"), &disabled_script, ModDestinationKind::ViseScript, true).unwrap();
        assert!(!disabled_script.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
