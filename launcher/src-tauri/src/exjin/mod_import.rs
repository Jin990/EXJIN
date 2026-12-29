// SPDX-License-Identifier: GPL-3.0-or-later
//! Native authorized local mod importer (Antigravity_FK, v0.1.10).
//!
//! - Validates filenames (no traversal, control chars, trailing dots/spaces, or
//!   reserved Windows device names).
//! - Rejects symlinks / Windows reparse points on both source and destination.
//! - Enforces allowlisted extensions (`.dll`, `.asi`, `.luau`, `.zip`) and 128 MiB cap.
//! - Verifies SHA-256 when provided.
//! - Requires explicit user consent (`user_confirmed == true`) before copying
//!   executable modifications (`.dll`/`.asi`).
//! - Never executes imported code and copies atomically via temp file + rename.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_MOD_BYTES: u64 = 128 * 1024 * 1024;
const ALLOWED_EXTS: &[&str] = &["dll", "asi", "luau", "zip"];

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportRequest {
    pub source_path: String,
    pub target_dir: String,
    pub expected_sha256: Option<String>,
    pub user_confirmed: bool,
    pub overwrite_confirmed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModImportResult {
    pub installed_path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub executable: bool,
    pub auto_executed: bool,
    pub conflict_overwritten: bool,
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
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
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = stem.strip_prefix(prefix) {
            if matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9") {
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

/// Validates and atomically copies an authorized local mod into `target_dir`.
pub fn import_local_mod(req: &LocalModImportRequest) -> Result<LocalModImportResult, String> {
    let src = PathBuf::from(req.source_path.trim());
    let dst_dir = PathBuf::from(req.target_dir.trim());
    if !src.is_absolute() || !dst_dir.is_absolute() {
        return Err("Source file and destination mods folder must be absolute paths.".into());
    }

    let src_meta = fs::symlink_metadata(&src)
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
    let ext = allowed_extension(&file_name)
        .ok_or_else(|| "Unsupported mod extension. Allowed: .dll, .asi, .luau, .zip.".to_owned())?;
    let executable = matches!(ext.as_str(), "dll" | "asi");

    if !req.user_confirmed {
        return Err(if executable {
            "Explicit user consent is required before importing executable mods (.dll/.asi).".into()
        } else {
            "Explicit user confirmation is required before importing a mod.".into()
        });
    }

    if dst_dir.exists() {
        let dir_meta = fs::symlink_metadata(&dst_dir)
            .map_err(|e| format!("Cannot inspect mods folder: {e}"))?;
        if is_link(&dir_meta) || !dir_meta.is_dir() {
            return Err("Destination mods folder must be a real directory (not a symlink).".into());
        }
    } else {
        fs::create_dir_all(&dst_dir).map_err(|e| format!("Cannot create mods folder: {e}"))?;
    }

    let dest = dst_dir.join(&file_name);
    if dest.parent() != Some(dst_dir.as_path()) {
        return Err("Destination path escaped mods folder.".into());
    }
    let mut conflict_overwritten = false;
    if let Ok(meta) = fs::symlink_metadata(&dest) {
        if is_link(&meta) {
            return Err("Refusing to overwrite a symlink or reparse point.".into());
        }
        if !req.overwrite_confirmed {
            return Err(format!("A mod named \"{file_name}\" already exists. Confirm replacement to overwrite."));
        }
        conflict_overwritten = true;
    }

    let mut input = File::open(&src).map_err(|e| format!("Cannot open source mod: {e}"))?;
    let tmp_path = dst_dir.join(format!(".{file_name}.exjin-tmp-{}", std::process::id()));
    let copy_result: io::Result<(u64, String)> = (|| {
        let mut out = File::create(&tmp_path)?;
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
            out.write_all(&buf[..n])?;
        }
        out.sync_all()?;
        Ok((total, format!("{:x}", hasher.finalize())))
    })();

    let (size_bytes, sha256) = match copy_result {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed while copying mod: {err}"));
        }
    };

    if let Some(expected_raw) = req.expected_sha256.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if expected_raw.len() != 64 || !expected_raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            let _ = fs::remove_file(&tmp_path);
            return Err("Expected SHA-256 hash is malformed.".into());
        }
        if sha256 != expected_raw.to_ascii_lowercase() {
            let _ = fs::remove_file(&tmp_path);
            return Err("SHA-256 integrity verification failed — mod was not installed.".into());
        }
    }

    if let Err(err) = fs::rename(&tmp_path, &dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to finalize mod installation: {err}"));
    }

    Ok(LocalModImportResult {
        installed_path: dest.display().to_string(),
        file_name,
        size_bytes,
        sha256,
        executable,
        auto_executed: false,
        conflict_overwritten,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_consent_sha256_conflict_and_blocks_bad_names() {
        assert!(!is_safe_filename("../evil.dll"));
        assert!(!is_safe_filename("CON.dll"));
        assert!(!is_safe_filename("bad.dll "));
        assert!(is_safe_filename("camera-fix.asi"));

        let base = std::env::temp_dir().join(format!("exjin-mod-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src")).unwrap();
        fs::create_dir_all(base.join("mods")).unwrap();
        let src = base.join("src/test.asi");
        fs::write(&src, b"hello-mod").unwrap();
        let good_hash = format!("{:x}", Sha256::digest(b"hello-mod"));

        let base_req = LocalModImportRequest {
            source_path: src.display().to_string(),
            target_dir: base.join("mods").display().to_string(),
            expected_sha256: Some(good_hash.clone()),
            user_confirmed: false,
            overwrite_confirmed: false,
        };
        assert!(import_local_mod(&base_req).is_err());

        let bad_hash = LocalModImportRequest {
            user_confirmed: true,
            expected_sha256: Some("0".repeat(64)),
            ..base_req.clone()
        };
        assert!(import_local_mod(&bad_hash).is_err());

        let ok = import_local_mod(&LocalModImportRequest { user_confirmed: true, ..base_req.clone() }).unwrap();
        assert_eq!(ok.sha256, good_hash);
        assert!(ok.executable);
        assert!(!ok.auto_executed);
        assert!(!ok.conflict_overwritten);

        // Second import without overwrite confirmation fails.
        assert!(import_local_mod(&LocalModImportRequest { user_confirmed: true, ..base_req.clone() }).is_err());
        let replaced = import_local_mod(&LocalModImportRequest {
            user_confirmed: true,
            overwrite_confirmed: true,
            ..base_req
        })
        .unwrap();
        assert!(replaced.conflict_overwritten);

        let _ = fs::remove_dir_all(&base);
    }
}
