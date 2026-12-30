// SPDX-License-Identifier: GPL-3.0-or-later
//! Native authorized local mod importer (Antigravity_FK, v0.1.10).
//!
//! Security guarantees:
//! - Destination directory is resolved strictly by the backend from validated
//!   configuration (`Config::load`), never from an arbitrary frontend path.
//! - Rejects `..` traversal and symlinks / Windows junctions / reparse points on
//!   source, destination, **and all existing ancestors**.
//! - Blocks reserved Windows device names (including `COM¹`–`COM³` / `LPT¹`–`LPT³`),
//!   trailing dots/spaces, and control characters.
//! - Uses exclusive CSPRNG-named `tempfile::NamedTempFile::new_in` (no predictable
//!   temp filenames) with automatic cleanup on every error path.
//! - Commits atomically via `persist_noclobber` (when overwrite is not confirmed)
//!   or `persist` (when overwrite IS confirmed), never replacing a symlink target.
//! - Requires explicit user consent (`user_confirmed == true`) for both
//!   executable (`.dll`/`.asi`) and scripted (`.luau`) mods; never executes code.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use super::cache::{is_link, validate_safe_absolute_dir};

pub const MAX_MOD_BYTES: u64 = 128 * 1024 * 1024;
const ALLOWED_EXTS: &[&str] = &["dll", "asi", "luau", "zip"];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportRequest {
    pub source_path: String,
    /// When true, installs into the backend-configured extra `mods_dir`;
    /// otherwise installs into the default `<runner_dir>/mods` directory.
    #[serde(default)]
    pub use_extra_mods_dir: bool,
    pub expected_sha256: Option<String>,
    pub user_confirmed: bool,
    pub overwrite_confirmed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportResult {
    pub installed_path: String,
    pub file_name: String,
    pub mod_kind: &'static str,
    pub size_bytes: u64,
    pub sha256: String,
    pub executable: bool,
    pub scripted: bool,
    pub auto_executed: bool,
    pub activation_note: &'static str,
    pub conflict_overwritten: bool,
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

/// Validates and atomically copies an authorized local mod into a backend-resolved
/// `trusted_dst_dir`.
pub fn import_local_mod_into(
    req: &LocalModImportRequest,
    trusted_dst_dir: &Path,
) -> Result<LocalModImportResult, String> {
    let src = Path::new(req.source_path.trim());
    let file_name = validate_source_file(src)?;
    let ext = allowed_extension(&file_name)
        .ok_or_else(|| "Unsupported mod extension. Allowed: .dll, .asi, .luau, .zip.".to_owned())?;
    let executable = matches!(ext.as_str(), "dll" | "asi");
    let scripted = ext == "luau";
    let mod_kind = if executable {
        "executable"
    } else if scripted {
        "script"
    } else {
        "archive"
    };

    if !req.user_confirmed {
        return Err(if executable {
            "Explicit user consent is required before importing executable mods (.dll/.asi).".into()
        } else if scripted {
            "Explicit user consent is required before importing scripted mods (.luau).".into()
        } else {
            "Explicit user confirmation is required before importing a mod archive.".into()
        });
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
    let dest = trusted_dst_dir.join(&file_name);
    if dest.parent() != Some(trusted_dst_dir) {
        return Err("Destination path escaped mods folder.".into());
    }

    let mut conflict_overwritten = false;
    if let Ok(meta) = fs::symlink_metadata(&dest) {
        if is_link(&meta) {
            return Err("Refusing to overwrite a symlink or reparse point.".into());
        }
        if !meta.is_file() {
            return Err("Destination path already exists and is not a regular file.".into());
        }
        if !req.overwrite_confirmed {
            return Err(format!(
                "A mod named \"{file_name}\" already exists. Confirm replacement to overwrite."
            ));
        }
        conflict_overwritten = true;
    }

    // Exclusive CSPRNG temporary file; automatically deleted on drop if any check fails.
    let mut tmp = NamedTempFile::new_in(&canon_dst)
        .map_err(|e| format!("Cannot allocate exclusive temporary file: {e}"))?;
    let mut input = File::open(src).map_err(|e| format!("Cannot open source mod: {e}"))?;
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

    let (size_bytes, sha256) = copy_res.map_err(|err| format!("Failed while staging mod: {err}"))?;

    if let Some(expected_raw) = req.expected_sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if expected_raw.len() != 64 || !expected_raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Expected SHA-256 hash is malformed.".into());
        }
        if sha256 != expected_raw.to_ascii_lowercase() {
            return Err("SHA-256 integrity verification failed — mod was not installed.".into());
        }
    }

    // Re-check destination safety immediately before atomic commit to shrink race window.
    validate_safe_absolute_dir(&canon_dst, true)?;
    let final_dest = canon_dst.join(&file_name);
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

    let activation_note = if executable {
        "Installed inactive until next game launch. Verify Native mods is enabled in the Mods tab."
    } else if scripted {
        "Installed as a Luau script. Requires VISE and vise-luau.asi to load on next launch."
    } else {
        "Archive stored only. Inspect and extract manually before enabling any binaries."
    };

    Ok(LocalModImportResult {
        installed_path: final_dest.display().to_string(),
        file_name,
        mod_kind,
        size_bytes,
        sha256,
        executable,
        scripted,
        auto_executed: false,
        activation_note,
        conflict_overwritten,
    })
}

const MAX_ARCHIVE_ENTRIES: usize = 512;
const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_COMPRESSION_RATIO: u64 = 100;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModPreview {
    pub file_name: String,
    pub mod_kind: &'static str,
    pub size_bytes: u64,
    pub sha256: String,
    pub executable: bool,
    pub scripted: bool,
    pub conflict_exists: bool,
    pub archive_safe: bool,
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

/// Read-only inspection of a local mod candidate (computes SHA-256, checks conflicts,
/// inspects `.zip` entries for traversal/symlinks/zip bombs/executables, and reads
/// optional `exjin-mod.json` metadata without extracting or executing anything).
pub fn preview_local_mod_into(source_path: &str, trusted_dst_dir: &Path) -> Result<LocalModPreview, String> {
    let src = Path::new(source_path.trim());
    let file_name = validate_source_file(src)?;
    let ext = allowed_extension(&file_name)
        .ok_or_else(|| "Unsupported mod extension. Allowed: .dll, .asi, .luau, .zip.".to_owned())?;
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

    let conflict_exists = trusted_dst_dir.exists()
        && fs::symlink_metadata(trusted_dst_dir.join(&file_name)).is_ok();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    if executable {
        warnings.push("Native binary mod (.dll/.asi) runs with full game permissions. Only import files you trust.".to_owned());
    } else if scripted {
        warnings.push("Luau script requires VISE and vise-luau.asi to load on next launch.".to_owned());
    }
    if conflict_exists {
        warnings.push(format!("A file named \"{file_name}\" already exists in the destination mods folder."));
    }

    let mut archive_safe = true;
    let mut archive_entry_count = 0usize;
    let mut archive_uncompressed_bytes = 0u64;
    let mut archive_executables = Vec::new();
    let mut archive_scripts = Vec::new();
    let mut manifest_json = None;

    if ext == "zip" {
        let zfile = File::open(src).map_err(|e| format!("Cannot reopen archive: {e}"))?;
        let mut archive = zip::ZipArchive::new(zfile)
            .map_err(|e| format!("Invalid ZIP archive: {e}"))?;
        archive_entry_count = archive.len();
        if archive_entry_count > MAX_ARCHIVE_ENTRIES {
            archive_safe = false;
            errors.push(format!("Archive has {archive_entry_count} entries (limit {MAX_ARCHIVE_ENTRIES})."));
        }
        let inspect_limit = archive_entry_count.min(MAX_ARCHIVE_ENTRIES);
        for i in 0..inspect_limit {
            let entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed reading archive entry {i}: {e}"))?;
            let raw_name = entry.name().to_owned();
            if entry.encrypted() {
                archive_safe = false;
                errors.push(format!("Encrypted archive entry \"{raw_name}\" is rejected."));
                continue;
            }
            if entry.unix_mode().is_some_and(|m| (m & 0o170000) == 0o120000) {
                archive_safe = false;
                errors.push(format!("Symlink archive entry \"{raw_name}\" is rejected."));
                continue;
            }
            if !is_safe_archive_path(&raw_name) {
                archive_safe = false;
                errors.push(format!("Unsafe archive entry path \"{raw_name}\" is rejected."));
                continue;
            }
            let uncomp = entry.size();
            let comp = entry.compressed_size();
            archive_uncompressed_bytes = archive_uncompressed_bytes.saturating_add(uncomp);
            if comp > 0 && uncomp / comp > MAX_COMPRESSION_RATIO && uncomp > 1024 * 1024 {
                archive_safe = false;
                errors.push(format!("Archive entry \"{raw_name}\" exceeds compression ratio safety cap."));
            }
            if archive_uncompressed_bytes > MAX_ARCHIVE_UNCOMPRESSED_BYTES {
                archive_safe = false;
                errors.push("Archive exceeds 256 MiB uncompressed safety cap.".to_owned());
                break;
            }
            let lower = raw_name.to_ascii_lowercase();
            if lower.ends_with(".dll") || lower.ends_with(".asi") || lower.ends_with(".exe")
                || lower.ends_with(".bat") || lower.ends_with(".cmd") || lower.ends_with(".ps1")
            {
                archive_executables.push(raw_name.clone());
            } else if lower.ends_with(".luau") {
                archive_scripts.push(raw_name.clone());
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
        if !archive_executables.is_empty() {
            warnings.push(format!(
                "Archive contains {} executable/native file(s): {}. Never auto-executed.",
                archive_executables.len(),
                archive_executables.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            ));
        }
    }

    Ok(LocalModPreview {
        file_name,
        mod_kind,
        size_bytes,
        sha256,
        executable,
        scripted,
        conflict_exists,
        archive_safe,
        archive_entry_count,
        archive_uncompressed_bytes,
        archive_executables,
        archive_scripts,
        manifest_json,
        warnings,
        errors,
    })
}

/// Safely removes a single regular mod file from a validated backend mods directory.
/// Rejects symlinks, junctions, directories, traversal, and unconfirmed requests.
pub fn uninstall_local_mod_in(
    trusted_dst_dir: &Path,
    file_name: &str,
    confirmed: bool,
) -> Result<LocalModUninstallResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before uninstalling a mod file.".into());
    }
    if !is_safe_filename(file_name) {
        return Err("Invalid mod filename.".into());
    }
    validate_safe_absolute_dir(trusted_dst_dir, true)?;
    let canon_dst = trusted_dst_dir
        .canonicalize()
        .map_err(|e| format!("Cannot resolve mods directory: {e}"))?;
    let target = canon_dst.join(file_name);
    if target.parent() != Some(canon_dst.as_path()) {
        return Err("Uninstall path escaped mods folder.".into());
    }
    let meta = fs::symlink_metadata(&target)
        .map_err(|e| format!("Mod file not found: {e}"))?;
    if is_link(&meta) {
        return Err("Refusing to remove a symlink or reparse point.".into());
    }
    if !meta.is_file() {
        return Err("Only regular mod files can be uninstalled from here.".into());
    }
    fs::remove_file(&target).map_err(|e| format!("Failed removing mod file: {e}"))?;
    Ok(LocalModUninstallResult {
        removed_path: target.display().to_string(),
        file_name: file_name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_consent_sha256_exclusive_atomic_install_and_blocks_bad_names() {
        assert!(!is_safe_filename("../evil.dll"));
        assert!(!is_safe_filename("CON.dll"));
        assert!(!is_safe_filename("COM¹.dll"));
        assert!(!is_safe_filename("bad.dll "));
        assert!(is_safe_filename("camera-fix.asi"));
        assert!(is_safe_filename("helper.luau"));

        let base = std::env::temp_dir().join(format!("exjin-mod-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("mods")).unwrap();
        let src_luau = base.join("src/script.luau");
        fs::write(&src_luau, b"print('safe')").unwrap();
        let good_hash = format!("{:x}", Sha256::digest(b"print('safe')"));

        let req = LocalModImportRequest {
            source_path: src_luau.display().to_string(),
            use_extra_mods_dir: false,
            expected_sha256: Some(good_hash.clone()),
            user_confirmed: false,
            overwrite_confirmed: false,
        };
        assert!(import_local_mod_into(&req, &base.join("mods")).is_err());

        let bad_hash = LocalModImportRequest {
            user_confirmed: true,
            expected_sha256: Some("0".repeat(64)),
            ..req.clone()
        };
        assert!(import_local_mod_into(&bad_hash, &base.join("mods")).is_err());
        // No stale temp files left after failed SHA-256 verification.
        assert_eq!(fs::read_dir(base.join("mods")).unwrap().count(), 0);

        let ok = import_local_mod_into(
            &LocalModImportRequest { user_confirmed: true, ..req.clone() },
            &base.join("mods"),
        )
        .unwrap();
        assert_eq!(ok.mod_kind, "script");
        assert!(ok.scripted);
        assert!(!ok.executable);
        assert!(!ok.auto_executed);
        assert_eq!(ok.sha256, good_hash);

        // Second import without overwrite confirmation fails atomically via persist_noclobber.
        assert!(
            import_local_mod_into(
                &LocalModImportRequest { user_confirmed: true, ..req.clone() },
                &base.join("mods"),
            )
            .is_err()
        );
        let replaced = import_local_mod_into(
            &LocalModImportRequest {
                user_confirmed: true,
                overwrite_confirmed: true,
                ..req
            },
            &base.join("mods"),
        )
        .unwrap();
        assert!(replaced.conflict_overwritten);
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_source_destination_and_target_overwrite() {
        let base = std::env::temp_dir().join(format!("exjin-mod-sym-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("mods")).unwrap();
        fs::write(base.join("src/real.asi"), b"payload").unwrap();
        std::os::unix::fs::symlink(base.join("src/real.asi"), base.join("src/link.asi")).unwrap();
        std::os::unix::fs::symlink(base.join("mods"), base.join("mods-link")).unwrap();
        std::os::unix::fs::symlink(base.join("src/real.asi"), base.join("mods/real.asi")).unwrap();

        let sym_src = LocalModImportRequest {
            source_path: base.join("src/link.asi").display().to_string(),
            use_extra_mods_dir: false,
            expected_sha256: None,
            user_confirmed: true,
            overwrite_confirmed: true,
        };
        assert!(import_local_mod_into(&sym_src, &base.join("mods")).is_err());

        let real_src = LocalModImportRequest {
            source_path: base.join("src/real.asi").display().to_string(),
            ..sym_src
        };
        assert!(import_local_mod_into(&real_src, &base.join("mods-link")).is_err());
        assert!(import_local_mod_into(&real_src, &base.join("mods")).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn previews_zip_archives_and_requires_confirmed_uninstall() {
        let base = std::env::temp_dir().join(format!("exjin-mod-prev-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("mods")).unwrap();

        let good_zip = base.join("src/pack.zip");
        {
            let f = File::create(&good_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("exjin-mod.json", opts).unwrap();
            zw.write_all(br#"{"id":"weather.demo","name":"Weather Demo","version":"1.0.0","category":"weather","requiredLoader":"vise-luau"}"#).unwrap();
            zw.start_file("scripts/demo.luau", opts).unwrap();
            zw.write_all(b"return true").unwrap();
            zw.start_file("bin/plugin.asi", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.finish().unwrap();
        }
        let preview = preview_local_mod_into(&good_zip.display().to_string(), &base.join("mods")).unwrap();
        assert!(preview.archive_safe);
        assert_eq!(preview.archive_entry_count, 3);
        assert_eq!(preview.archive_executables, vec!["bin/plugin.asi"]);
        assert_eq!(preview.archive_scripts, vec!["scripts/demo.luau"]);
        assert!(preview.manifest_json.is_some());

        let bad_zip = base.join("src/evil.zip");
        {
            let f = File::create(&bad_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.dll", opts).unwrap();
            zw.write_all(b"bad").unwrap();
            zw.finish().unwrap();
        }
        let bad = preview_local_mod_into(&bad_zip.display().to_string(), &base.join("mods")).unwrap();
        assert!(!bad.archive_safe);
        assert!(!bad.errors.is_empty());

        let target = base.join("mods/keep.luau");
        fs::write(&target, b"local x = 1").unwrap();
        assert!(uninstall_local_mod_in(&base.join("mods"), "keep.luau", false).is_err());
        assert!(uninstall_local_mod_in(&base.join("mods"), "../keep.luau", true).is_err());
        assert!(target.exists());
        let removed = uninstall_local_mod_in(&base.join("mods"), "keep.luau", true).unwrap();
        assert_eq!(removed.file_name, "keep.luau");
        assert!(!target.exists());
        let _ = fs::remove_dir_all(&base);
    }
}
