// SPDX-License-Identifier: GPL-3.0-or-later
//! Native EXJIN cache scanner & safe selective cleanup executor (Antigravity_FK, v0.1.10).
//!
//! - Classifies shader, pipeline, streaming, and temporary cache entries.
//! - Rejects symlinks / Windows reparse points so cleanup can never escape `cache_dir`.
//! - Never auto-deletes compatible caches; blocks cleanup while game/shader prep/update runs.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheCategory {
    ShaderCache,
    PipelineCache,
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

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheBucketInfo {
    pub id: String,
    pub label: String,
    pub category: CacheCategory,
    pub path: String,
    pub bytes: u64,
    pub file_count: u64,
    pub compatible_with_current_build: bool,
    pub protection: CacheProtection,
    pub obsolete_hint: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheScanReport {
    pub root: String,
    pub exists: bool,
    pub total_bytes: u64,
    pub shader_bytes: u64,
    pub pipeline_bytes: u64,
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

pub fn classify_name(rel_lower: &str, obsolete: bool) -> (CacheCategory, CacheProtection) {
    if rel_lower.contains("tmp")
        || rel_lower.contains("temp")
        || rel_lower.ends_with(".part")
        || rel_lower.ends_with(".partial")
        || rel_lower.ends_with(".lock")
    {
        return (CacheCategory::Temporary, CacheProtection::Temporary);
    }
    let prot = if obsolete {
        CacheProtection::Rebuildable
    } else {
        CacheProtection::Protected
    };
    if rel_lower.contains("pipeline") || rel_lower.ends_with(".pso") || rel_lower.contains("dxil-cache") {
        return (CacheCategory::PipelineCache, prot);
    }
    if rel_lower.contains("shader") || rel_lower.ends_with(".shcache") || rel_lower.ends_with(".spv") {
        return (CacheCategory::ShaderCache, prot);
    }
    if rel_lower.contains("stream") || rel_lower.contains("texture-cache") || rel_lower.contains("texcache") {
        return (CacheCategory::StreamingCache, prot);
    }
    (CacheCategory::Unknown, prot)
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

/// Scans `cache_dir` top-level entries without modifying anything on disk.
pub fn scan_cache_dir(cache_dir: &Path) -> CacheScanReport {
    let mut report = CacheScanReport {
        root: cache_dir.display().to_string(),
        exists: cache_dir.is_dir(),
        total_bytes: 0,
        shader_bytes: 0,
        pipeline_bytes: 0,
        streaming_bytes: 0,
        temporary_bytes: 0,
        protected_bytes: 0,
        reclaimable_temp_bytes: 0,
        skipped_links: 0,
        buckets: Vec::new(),
    };
    if !report.exists {
        return report;
    }

    let Ok(entries) = fs::read_dir(cache_dir) else {
        return report;
    };
    let mut loose_tmp = (0u64, 0u64);
    let mut loose_shader = (0u64, 0u64);
    let mut loose_pipe = (0u64, 0u64);
    let mut loose_stream = (0u64, 0u64);
    let mut loose_other = (0u64, 0u64);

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
        let obsolete = lower.contains(".old") || lower.contains(".bak") || lower.contains("obsolete");
        let (category, protection) = classify_name(&lower, obsolete);

        if meta.is_dir() {
            let (bytes, files) = dir_size(&path, &mut report.skipped_links);
            report.buckets.push(CacheBucketInfo {
                id: format!("dir:{name}"),
                label: name.clone(),
                category,
                path: path.display().to_string(),
                bytes,
                file_count: files,
                compatible_with_current_build: !obsolete,
                protection,
                obsolete_hint: obsolete.then(|| "Marked old/backup folder".to_owned()),
            });
        } else if meta.is_file() {
            let sz = meta.len();
            match category {
                CacheCategory::Temporary => { loose_tmp.0 += sz; loose_tmp.1 += 1; }
                CacheCategory::ShaderCache => { loose_shader.0 += sz; loose_shader.1 += 1; }
                CacheCategory::PipelineCache => { loose_pipe.0 += sz; loose_pipe.1 += 1; }
                CacheCategory::StreamingCache => { loose_stream.0 += sz; loose_stream.1 += 1; }
                CacheCategory::Unknown => { loose_other.0 += sz; loose_other.1 += 1; }
            }
        }
    }

    for (id, label, category, protection, (bytes, file_count)) in [
        ("group:temporary", "Temporary cache files", CacheCategory::Temporary, CacheProtection::Temporary, loose_tmp),
        ("group:shader", "Shader cache files", CacheCategory::ShaderCache, CacheProtection::Protected, loose_shader),
        ("group:pipeline", "Pipeline cache files", CacheCategory::PipelineCache, CacheProtection::Protected, loose_pipe),
        ("group:streaming", "Streaming cache files", CacheCategory::StreamingCache, CacheProtection::Protected, loose_stream),
        ("group:other", "Other cache files", CacheCategory::Unknown, CacheProtection::Protected, loose_other),
    ] {
        if file_count > 0 {
            report.buckets.push(CacheBucketInfo {
                id: id.to_owned(),
                label: label.to_owned(),
                category,
                path: cache_dir.display().to_string(),
                bytes,
                file_count,
                compatible_with_current_build: protection != CacheProtection::Temporary,
                protection,
                obsolete_hint: None,
            });
        }
    }

    for b in &report.buckets {
        report.total_bytes = report.total_bytes.saturating_add(b.bytes);
        match b.category {
            CacheCategory::ShaderCache => report.shader_bytes += b.bytes,
            CacheCategory::PipelineCache => report.pipeline_bytes += b.bytes,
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

fn remove_tree_no_follow(path: &Path) -> io::Result<(u64, u64)> {
    let meta = fs::symlink_metadata(path)?;
    if is_link(&meta) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Refusing to follow symlink or reparse point"));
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
        let p = entry.path();
        let (b, f) = remove_tree_no_follow(&p)?;
        bytes = bytes.saturating_add(b);
        files += f;
    }
    fs::remove_dir(path)?;
    Ok((bytes, files))
}

/// Executes user-confirmed selective cleanup inside `cache_dir`.
/// Compatible/protected buckets are skipped unless `allow_compatible` is true.
pub fn clean_selected(
    cache_dir: &Path,
    bucket_ids: &[String],
    confirmed: bool,
    allow_compatible: bool,
) -> Result<CacheCleanResult, String> {
    if !confirmed {
        return Err("Explicit user confirmation is required before deleting cache files.".into());
    }
    let report = scan_cache_dir(cache_dir);
    if !report.exists {
        return Err("Cache directory does not exist.".into());
    }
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
        if bucket.protection == CacheProtection::Protected && bucket.compatible_with_current_build && !allow_compatible {
            result.skipped_protected.push(id.clone());
            continue;
        }
        if let Some(name) = id.strip_prefix("dir:") {
            let target: PathBuf = cache_dir.join(name);
            if target.parent() != Some(cache_dir) {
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
                let (cat, _) = classify_name(&lower, false);
                let matches = matches!(
                    (group, cat),
                    ("temporary", CacheCategory::Temporary)
                        | ("shader", CacheCategory::ShaderCache)
                        | ("pipeline", CacheCategory::PipelineCache)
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
    fn scans_and_preserves_compatible_caches_by_default() {
        let dir = std::env::temp_dir().join(format!("exjin-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("shaders")).unwrap();
        fs::create_dir_all(dir.join("tmp")).unwrap();
        fs::write(dir.join("shaders/main.shcache"), vec![1u8; 64]).unwrap();
        fs::write(dir.join("tmp/dl.part"), vec![2u8; 32]).unwrap();
        fs::write(dir.join("orphan.partial"), vec![3u8; 16]).unwrap();

        let report = scan_cache_dir(&dir);
        assert_eq!(report.total_bytes, 112);
        assert_eq!(report.protected_bytes, 64);
        assert_eq!(report.temporary_bytes, 48);

        assert!(clean_selected(&dir, &["dir:tmp".into()], false, false).is_err());

        let res = clean_selected(
            &dir,
            &["dir:shaders".into(), "dir:tmp".into(), "group:temporary".into()],
            true,
            false,
        )
        .unwrap();
        assert_eq!(res.reclaimed_bytes, 48);
        assert_eq!(res.skipped_protected, vec!["dir:shaders".to_owned()]);
        assert!(dir.join("shaders/main.shcache").exists());
        assert!(!dir.join("tmp").exists());
        assert!(!dir.join("orphan.partial").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
