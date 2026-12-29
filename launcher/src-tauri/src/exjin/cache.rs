// SPDX-License-Identifier: GPL-3.0-or-later
//! Native EXJIN cache scanner & safe selective cleanup executor (Antigravity_FK, v0.1.10).
//!
//! Security & preservation guarantees:
//! - Always operates inside a backend-resolved, validated `cache_dir` (never arbitrary frontend roots).
//! - Rejects `..` traversal and symlinks / Windows junctions / reparse points on
//!   the root, **all ancestors**, and every visited child entry.
//! - Never marks a cache incompatible based on filename substrings like `.old`,
//!   `.bak`, or `obsolete`. Compatibility requires trustworthy metadata; unknown
//!   entries default to `Protected`.
//! - Recognizes real EXJIN cache directories (`shaders`, `pipelines`, `dstorage`,
//!   `image`/`images`, `streaming`).
//! - Requires explicit `confirmed: true` before deleting anything.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheCategory {
    ShaderCache,
    PipelineCache,
    DirectStorageCache,
    ImageCache,
    StreamingCache,
    Temporary,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheProtection {
    Protected,
    Rebuildable,
    Temporary,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CompatibilityState {
    Compatible,
    Incompatible,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheBucketInfo {
    pub id: String,
    pub label: String,
    pub category: CacheCategory,
    pub path: String,
    pub bytes: u64,
    pub file_count: u64,
    pub compatibility: CompatibilityState,
    pub compatibility_source: String,
    pub protection: CacheProtection,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheScanReport {
    pub root: String,
    pub exists: bool,
    pub total_bytes: u64,
    pub shader_bytes: u64,
    pub pipeline_bytes: u64,
    pub direct_storage_bytes: u64,
    pub image_bytes: u64,
    pub streaming_bytes: u64,
    pub temporary_bytes: u64,
    pub protected_bytes: u64,
    pub reclaimable_temp_bytes: u64,
    pub skipped_links: u64,
    pub buckets: Vec<CacheBucketInfo>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheCleanResult {
    pub deleted_buckets: Vec<String>,
    pub skipped_protected: Vec<String>,
    pub reclaimed_bytes: u64,
    pub deleted_files: u64,
    pub errors: Vec<String>,
}

pub(crate) fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT (symlinks & junctions)
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

/// Rejects `..` components and verifies no existing component or ancestor of
/// `path` is a symlink, junction, or Windows reparse point.
pub(crate) fn validate_safe_absolute_dir(path: &Path, require_exists: bool) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Directory path must be absolute.".into());
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Directory path must not contain parent traversal ('..').".into());
    }
    for ancestor in path.ancestors() {
        // A Windows drive prefix alone (e.g. C:) is not an absolute directory.
        if !ancestor.is_absolute() { continue; }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                if is_link(&meta) {
                    return Err(format!(
                        "Refusing unsafe symlink, junction, or reparse point in path: {}",
                        ancestor.display()
                    ));
                }
                if ancestor == path && !meta.is_dir() {
                    return Err("Target path is not a regular directory.".into());
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if require_exists && ancestor == path {
                    return Err("Cache directory does not exist.".into());
                }
            }
            Err(err) => {
                return Err(format!("Cannot inspect path {}: {err}", ancestor.display()));
            }
        }
    }
    Ok(())
}

/// Classifies a cache folder/file strictly by real EXJIN cache roles.
/// Never treats `.old`, `.bak`, or `obsolete` filenames as incompatible.
pub fn classify_name(rel_lower: &str) -> (CacheCategory, CacheProtection) {
    if rel_lower == "temp"
        || rel_lower == "tmp"
        || rel_lower.ends_with(".part")
        || rel_lower.ends_with(".partial")
        || rel_lower.ends_with(".tmp")
        || rel_lower.ends_with(".lock")
    {
        return (CacheCategory::Temporary, CacheProtection::Temporary);
    }
    if rel_lower == "pipelines"
        || rel_lower == "pipeline-cache"
        || rel_lower == "pipeline_cache"
        || rel_lower.ends_with(".pso")
    {
        return (CacheCategory::PipelineCache, CacheProtection::Protected);
    }
    if rel_lower == "shaders"
        || rel_lower == "shader-cache"
        || rel_lower == "shader_cache"
        || rel_lower.ends_with(".shcache")
        || rel_lower.ends_with(".spv")
    {
        return (CacheCategory::ShaderCache, CacheProtection::Protected);
    }
    if rel_lower == "dstorage"
        || rel_lower == "dstorage-store"
        || rel_lower == "inflate_cache"
        || rel_lower == "data.bin"
        || rel_lower == "index.bin"
        || (rel_lower.starts_with("zlib-") && (rel_lower.ends_with(".dat") || rel_lower.ends_with(".idx")))
    {
        return (CacheCategory::DirectStorageCache, CacheProtection::Protected);
    }
    if rel_lower == "image"
        || rel_lower == "images"
        || rel_lower == "image-cache"
        || rel_lower == "image_cache"
        || rel_lower == "imgcache"
    {
        return (CacheCategory::ImageCache, CacheProtection::Protected);
    }
    if rel_lower == "stream"
        || rel_lower == "streaming"
        || rel_lower == "streaming-cache"
        || rel_lower == "texcache"
    {
        return (CacheCategory::StreamingCache, CacheProtection::Protected);
    }
    // Unknown caches remain protected by default so user data is never wiped blindly.
    (CacheCategory::Unknown, CacheProtection::Protected)
}

/// Reads optional trustworthy compatibility metadata (`.exjin-cache-meta.json`)
/// inside a cache bucket directory. Absence or parse failure returns `Unknown`
/// (which keeps the bucket `Protected`).
fn read_bucket_compatibility(dir: &Path, current_version: Option<&str>) -> (CompatibilityState, String) {
    let meta_path = dir.join(".exjin-cache-meta.json");
    let Ok(meta) = fs::symlink_metadata(&meta_path) else {
        return (CompatibilityState::Unknown, "no metadata (protected by default)".to_owned());
    };
    if is_link(&meta) || !meta.is_file() || meta.len() > 64 * 1024 {
        return (CompatibilityState::Unknown, "untrusted metadata (protected by default)".to_owned());
    }
    let Ok(raw) = fs::read_to_string(&meta_path) else {
        return (CompatibilityState::Unknown, "unreadable metadata (protected by default)".to_owned());
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return (CompatibilityState::Unknown, "invalid metadata JSON (protected by default)".to_owned());
    };
    if let Some(compat) = val.get("compatible").and_then(|v| v.as_bool()) {
        if compat {
            return (CompatibilityState::Compatible, "metadata compatible=true".to_owned());
        }
        let reason = val
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("explicitly marked incompatible in metadata");
        return (CompatibilityState::Incompatible, reason.to_owned());
    }
    if let (Some(stored_ver), Some(cur_ver)) = (
        val.get("buildVersion").and_then(|v| v.as_str()),
        current_version,
    ) {
        if stored_ver == cur_ver {
            return (CompatibilityState::Compatible, format!("buildVersion={stored_ver}"));
        }
        return (
            CompatibilityState::Unknown,
            format!("stored buildVersion={stored_ver} (protected until verified)"),
        );
    }
    (CompatibilityState::Unknown, "incomplete metadata (protected by default)".to_owned())
}

fn dir_size(path: &Path, skipped_links: &mut u64) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    let Ok(entries) = fs::read_dir(path) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_link(&meta) {
            *skipped_links += 1;
            continue;
        }
        if meta.is_file() {
            bytes = bytes.saturating_add(meta.len());
            files += 1;
        } else if meta.is_dir() {
            let (b, f) = dir_size(&p, skipped_links);
            bytes = bytes.saturating_add(b);
            files += f;
        }
    }
    (bytes, files)
}

/// Scans the validated backend `cache_dir` without modifying anything on disk.
pub fn scan_cache_dir(cache_dir: &Path, current_version: Option<&str>) -> CacheScanReport {
    let root_ok = validate_safe_absolute_dir(cache_dir, true).is_ok();
    let mut report = CacheScanReport {
        root: cache_dir.display().to_string(),
        exists: root_ok,
        total_bytes: 0,
        shader_bytes: 0,
        pipeline_bytes: 0,
        direct_storage_bytes: 0,
        image_bytes: 0,
        streaming_bytes: 0,
        temporary_bytes: 0,
        protected_bytes: 0,
        reclaimable_temp_bytes: 0,
        skipped_links: 0,
        buckets: Vec::new(),
    };
    if !root_ok {
        return report;
    }

    let Ok(entries) = fs::read_dir(cache_dir) else {
        return report;
    };
    let mut loose: [(CacheCategory, &str, &str, CacheProtection, u64, u64); 7] = [
        (CacheCategory::Temporary, "group:temporary", "Temporary cache files", CacheProtection::Temporary, 0, 0),
        (CacheCategory::ShaderCache, "group:shader", "Shader cache files", CacheProtection::Protected, 0, 0),
        (CacheCategory::PipelineCache, "group:pipeline", "Pipeline cache files", CacheProtection::Protected, 0, 0),
        (CacheCategory::DirectStorageCache, "group:dstorage", "DirectStorage cache files", CacheProtection::Protected, 0, 0),
        (CacheCategory::ImageCache, "group:image", "Image cache files", CacheProtection::Protected, 0, 0),
        (CacheCategory::StreamingCache, "group:streaming", "Streaming cache files", CacheProtection::Protected, 0, 0),
        (CacheCategory::Unknown, "group:other", "Other cache files (protected)", CacheProtection::Protected, 0, 0),
    ];

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&meta) {
            report.skipped_links += 1;
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        let (category, base_protection) = classify_name(&lower);

        if meta.is_dir() {
            let (bytes, files) = dir_size(&path, &mut report.skipped_links);
            let (compat, compat_src) = if category == CacheCategory::Temporary {
                (CompatibilityState::Unknown, "temporary folder".to_owned())
            } else {
                read_bucket_compatibility(&path, current_version)
            };
            let protection = if category == CacheCategory::Temporary {
                CacheProtection::Temporary
            } else if compat == CompatibilityState::Incompatible {
                CacheProtection::Rebuildable
            } else {
                base_protection
            };
            report.buckets.push(CacheBucketInfo {
                id: format!("dir:{name}"),
                label: name,
                category,
                path: path.display().to_string(),
                bytes,
                file_count: files,
                compatibility: compat,
                compatibility_source: compat_src,
                protection,
            });
        } else if meta.is_file() {
            let idx = match category {
                CacheCategory::Temporary => 0,
                CacheCategory::ShaderCache => 1,
                CacheCategory::PipelineCache => 2,
                CacheCategory::DirectStorageCache => 3,
                CacheCategory::ImageCache => 4,
                CacheCategory::StreamingCache => 5,
                CacheCategory::Unknown => 6,
            };
            loose[idx].4 = loose[idx].4.saturating_add(meta.len());
            loose[idx].5 += 1;
        }
    }

    for (category, id, label, protection, bytes, file_count) in loose {
        if file_count > 0 {
            report.buckets.push(CacheBucketInfo {
                id: id.to_owned(),
                label: label.to_owned(),
                category,
                path: cache_dir.display().to_string(),
                bytes,
                file_count,
                compatibility: CompatibilityState::Unknown,
                compatibility_source: if protection == CacheProtection::Temporary {
                    "temporary extension".to_owned()
                } else {
                    "no metadata (protected by default)".to_owned()
                },
                protection,
            });
        }
    }

    for b in &report.buckets {
        report.total_bytes = report.total_bytes.saturating_add(b.bytes);
        match b.category {
            CacheCategory::ShaderCache => report.shader_bytes += b.bytes,
            CacheCategory::PipelineCache => report.pipeline_bytes += b.bytes,
            CacheCategory::DirectStorageCache => report.direct_storage_bytes += b.bytes,
            CacheCategory::ImageCache => report.image_bytes += b.bytes,
            CacheCategory::StreamingCache => report.streaming_bytes += b.bytes,
            CacheCategory::Temporary => {
                report.temporary_bytes += b.bytes;
                report.reclaimable_temp_bytes += b.bytes;
            }
            CacheCategory::Unknown => {}
        }
        if b.protection == CacheProtection::Protected {
            report.protected_bytes += b.bytes;
        }
    }
    report.buckets.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    report
}

fn validate_single_child_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
    {
        return Err("Invalid cache entry name.".into());
    }
    Ok(())
}

fn remove_tree_no_follow(path: &Path) -> io::Result<(u64, u64)> {
    let meta = fs::symlink_metadata(path)?;
    if is_link(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Refusing to follow symlink, junction, or reparse point",
        ));
    }
    if meta.is_file() {
        let len = meta.len();
        fs::remove_file(path)?;
        return Ok((len, 1));
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let (b, f) = remove_tree_no_follow(&entry.path())?;
        bytes = bytes.saturating_add(b);
        files += f;
    }
    fs::remove_dir(path)?;
    Ok((bytes, files))
}

/// Executes user-confirmed selective cleanup strictly inside validated `cache_dir`.
/// Protected/unknown caches are always skipped unless `allow_compatible` is true.
pub fn clean_selected(
    cache_dir: &Path,
    bucket_ids: &[String],
    confirmed: bool,
    allow_compatible: bool,
    current_version: Option<&str>,
) -> Result<CacheCleanResult, String> {
    if !confirmed {
        return Err("Explicit user confirmation is required before deleting cache files.".into());
    }
    validate_safe_absolute_dir(cache_dir, true)?;
    if cache_dir.parent().is_none_or(|p| !p.is_absolute()) {
        return Err("Refusing to clean an entire filesystem root.".into());
    }
    let canon_root = cache_dir
        .canonicalize()
        .map_err(|e| format!("Cannot resolve cache root: {e}"))?;
    let report = scan_cache_dir(cache_dir, current_version);

    let mut result = CacheCleanResult {
        deleted_buckets: Vec::new(),
        skipped_protected: Vec::new(),
        reclaimed_bytes: 0,
        deleted_files: 0,
        errors: Vec::new(),
    };

    for id in bucket_ids {
        let Some(bucket) = report.buckets.iter().find(|b| &b.id == id) else {
            continue;
        };
        if bucket.protection == CacheProtection::Protected && !allow_compatible {
            result.skipped_protected.push(id.clone());
            continue;
        }
        if let Some(name) = id.strip_prefix("dir:") {
            if let Err(err) = validate_single_child_name(name) {
                result.errors.push(err);
                continue;
            }
            let target: PathBuf = cache_dir.join(name);
            let meta = match fs::symlink_metadata(&target) {
                Ok(m) => m,
                Err(e) => {
                    result.errors.push(format!("{id}: {e}"));
                    continue;
                }
            };
            if is_link(&meta) {
                result.errors.push(format!("{id}: refused symlink or reparse point"));
                continue;
            }
            if target.parent() != Some(cache_dir)
                || !target.canonicalize().is_ok_and(|c| c.starts_with(&canon_root) && c != canon_root)
            {
                result.errors.push(format!("Skipped unsafe path for {id}"));
                continue;
            }
            match remove_tree_no_follow(&target) {
                Ok((b, f)) => {
                    result.reclaimed_bytes += b;
                    result.deleted_files += f;
                    result.deleted_buckets.push(id.clone());
                }
                Err(err) => result.errors.push(format!("{id}: {err}")),
            }
        } else if let Some(group) = id.strip_prefix("group:") {
            let Ok(entries) = fs::read_dir(cache_dir) else {
                continue;
            };
            let mut removed_any = false;
            for entry in entries.flatten() {
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else { continue };
                if is_link(&meta) || !meta.is_file() {
                    continue;
                }
                let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                let (cat, _) = classify_name(&lower);
                let matches = matches!(
                    (group, cat),
                    ("temporary", CacheCategory::Temporary)
                        | ("shader", CacheCategory::ShaderCache)
                        | ("pipeline", CacheCategory::PipelineCache)
                        | ("dstorage", CacheCategory::DirectStorageCache)
                        | ("image", CacheCategory::ImageCache)
                        | ("streaming", CacheCategory::StreamingCache)
                        | ("other", CacheCategory::Unknown)
                );
                if matches {
                    match fs::remove_file(&p) {
                        Ok(()) => {
                            result.reclaimed_bytes += meta.len();
                            result.deleted_files += 1;
                            removed_any = true;
                        }
                        Err(err) => result.errors.push(format!("{}: {err}", entry.file_name().to_string_lossy())),
                    }
                }
            }
            if removed_any {
                result.deleted_buckets.push(id.clone());
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_bak_and_obsolete_names_remain_protected_without_metadata() {
        let dir = std::env::temp_dir().join(format!("exjin-cache-prot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("shaders.old")).unwrap();
        fs::create_dir_all(dir.join("pipelines")).unwrap();
        fs::create_dir_all(dir.join("dstorage")).unwrap();
        fs::create_dir_all(dir.join("image-cache")).unwrap();
        fs::create_dir_all(dir.join("obsolete-backup.bak")).unwrap();
        fs::create_dir_all(dir.join("temp")).unwrap();
        fs::write(dir.join("shaders.old/keep.bin"), vec![1u8; 32]).unwrap();
        fs::write(dir.join("pipelines/p.pso"), vec![2u8; 16]).unwrap();
        fs::write(dir.join("dstorage/data.bin"), vec![3u8; 20]).unwrap();
        fs::write(dir.join("image-cache/i.bin"), vec![4u8; 12]).unwrap();
        fs::write(dir.join("obsolete-backup.bak/x.bin"), vec![5u8; 10]).unwrap();
        fs::write(dir.join("temp/a.part"), vec![6u8; 8]).unwrap();

        let report = scan_cache_dir(&dir, Some("0.1.10"));
        assert_eq!(report.pipeline_bytes, 16);
        assert_eq!(report.direct_storage_bytes, 20);
        assert_eq!(report.image_bytes, 12);
        assert_eq!(report.temporary_bytes, 8);
        assert_eq!(report.protected_bytes, 90);

        let res = clean_selected(
            &dir,
            &[
                "dir:shaders.old".into(),
                "dir:obsolete-backup.bak".into(),
                "dir:dstorage".into(),
                "dir:temp".into(),
            ],
            true,
            false,
            Some("0.1.10"),
        )
        .unwrap();
        assert_eq!(res.reclaimed_bytes, 8);
        assert_eq!(res.skipped_protected.len(), 3);
        assert!(dir.join("shaders.old/keep.bin").exists());
        assert!(dir.join("obsolete-backup.bak/x.bin").exists());
        assert!(dir.join("dstorage/data.bin").exists());
        assert!(!dir.join("temp").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn explicit_incompatible_metadata_allows_rebuildable_cleanup() {
        let dir = std::env::temp_dir().join(format!("exjin-cache-meta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("shaders")).unwrap();
        fs::write(dir.join("shaders/a.shcache"), vec![1u8; 40]).unwrap();
        fs::write(
            dir.join("shaders/.exjin-cache-meta.json"),
            r#"{"compatible":false,"reason":"driver ABI mismatch"}"#,
        )
        .unwrap();

        let report = scan_cache_dir(&dir, Some("0.1.10"));
        let sh = report.buckets.iter().find(|b| b.id == "dir:shaders").unwrap();
        assert_eq!(sh.compatibility, CompatibilityState::Incompatible);
        assert_eq!(sh.protection, CacheProtection::Rebuildable);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_cache_root_and_ancestor() {
        let base = std::env::temp_dir().join(format!("exjin-cache-sym-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("real")).unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
        assert!(validate_safe_absolute_dir(&base.join("link"), true).is_err());
        assert!(validate_safe_absolute_dir(&base.join("link/child"), false).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
