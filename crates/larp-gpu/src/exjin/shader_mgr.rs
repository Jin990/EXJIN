//! EXJIN Shader — original compilation scheduler, compatibility validator,
//! selective corruption recovery, and atomic cache writer (GPL-3.0-or-later).
//!
//! Operates strictly on abstract keys and synthetic byte payloads; contains no
//! proprietary shaders or game assets. Keeps background preparation bounded
//! under physical RAM headroom, prevents duplicate concurrent compilations,
//! validates cache identities without blindly invalidating compatible legacy
//! entries, and performs atomic temp-file writes with safe cleanup on error.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::Path;

/// Priority class for shader/pipeline compilation work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompilePriority {
    /// Required immediately by a live draw/dispatch.
    DrawCritical = 0,
    /// Warm preload from manifest or upcoming scene.
    Preload = 1,
    /// Speculative or maintenance compilation.
    Background = 2,
}

/// Complete compatibility fingerprint for a cached shader or pipeline artifact.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CacheIdentity {
    pub format_version: u32,
    pub compiler_version: String,
    pub config_digest: String,
    pub adapter_vendor: u32,
    pub adapter_arch: String,
    pub driver_version: String,
}

/// Compatibility verdict comparing a stored entry against the running host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompatVerdict {
    /// Exact match; entry may be reused directly.
    ExactMatch,
    /// Older format/driver tag explicitly declared compatible with this build.
    LegacyCompatible,
    /// Incompatible compiler, config, adapter, or driver; rebuild without wiping others.
    Incompatible(&'static str),
}

/// Validates cache entry compatibility without invalidating unrelated entries.
pub fn validate_compatibility(
    stored: &CacheIdentity,
    current: &CacheIdentity,
    compatible_legacy_formats: &[u32],
) -> CompatVerdict {
    if stored.adapter_vendor != current.adapter_vendor || stored.adapter_arch != current.adapter_arch {
        return CompatVerdict::Incompatible("adapter mismatch");
    }
    if stored.compiler_version != current.compiler_version {
        return CompatVerdict::Incompatible("compiler version mismatch");
    }
    if stored.config_digest != current.config_digest {
        return CompatVerdict::Incompatible("translation config digest mismatch");
    }
    if stored.driver_version != current.driver_version {
        return CompatVerdict::Incompatible("driver version mismatch");
    }
    if stored.format_version == current.format_version {
        CompatVerdict::ExactMatch
    } else if compatible_legacy_formats.contains(&stored.format_version) {
        CompatVerdict::LegacyCompatible
    } else {
        CompatVerdict::Incompatible("unsupported cache format version")
    }
}

/// Integrity state of a single cache entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryHealth {
    Valid,
    CorruptChecksum,
    Truncated,
    Quarantined,
}

/// Tracks selective quarantine/recovery of damaged cache entries so one bad
/// entry never triggers a full cache wipe.
#[derive(Default)]
pub struct CacheHealthTracker {
    quarantined: HashSet<String>,
    recovered: u64,
    corrupted: u64,
}

impl CacheHealthTracker {
    /// Verifies payload length and FNV-1a 64-bit checksum (generic integrity check).
    pub fn check_payload(&mut self, key: &str, bytes: &[u8], min_len: usize, expected_fnv64: u64) -> EntryHealth {
        if self.quarantined.contains(key) {
            return EntryHealth::Quarantined;
        }
        if bytes.len() < min_len {
            self.quarantined.insert(key.to_owned());
            self.corrupted = self.corrupted.saturating_add(1);
            return EntryHealth::Truncated;
        }
        if fnv1a_64(bytes) != expected_fnv64 {
            self.quarantined.insert(key.to_owned());
            self.corrupted = self.corrupted.saturating_add(1);
            return EntryHealth::CorruptChecksum;
        }
        EntryHealth::Valid
    }

    /// Clears a quarantined key once an atomic replacement write succeeds.
    pub fn mark_recovered(&mut self, key: &str) {
        if self.quarantined.remove(key) {
            self.recovered = self.recovered.saturating_add(1);
        }
    }

    pub fn is_quarantined(&self, key: &str) -> bool {
        self.quarantined.contains(key)
    }

    pub fn corrupted_count(&self) -> u64 {
        self.corrupted
    }

    pub fn recovered_count(&self) -> u64 {
        self.recovered
    }
}

/// Simple deterministic FNV-1a 64-bit integrity hash (no external crate required).
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3u64);
    }
    hash
}

/// Deduplicated priority compilation scheduler with RAM admission guard.
pub struct CompileScheduler {
    queues: [VecDeque<String>; 3],
    queued_prio: HashMap<String, CompilePriority>,
    in_flight: HashSet<String>,
    ram_floor_mb: u32,
    deduped: u64,
    ram_deferred: u64,
    demand_stalls: u64,
    max_demand_stall_ms: u64,
    yield_until_frame: u64,
}

impl CompileScheduler {
    pub fn new(ram_floor_mb: u32) -> Self {
        Self {
            queues: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
            queued_prio: HashMap::new(),
            in_flight: HashSet::new(),
            ram_floor_mb,
            deduped: 0,
            ram_deferred: 0,
            demand_stalls: 0,
            max_demand_stall_ms: 0,
            yield_until_frame: 0,
        }
    }

    /// Records a demand pipeline stall (ms) and activates a bounded preload
    /// yield window so the driver compiler prioritizes active draws/dispatches.
    pub fn note_demand_stall(&mut self, stall_ms: u64, now_frame: u64) {
        if stall_ms < 50 {
            return;
        }
        self.demand_stalls = self.demand_stalls.saturating_add(1);
        self.max_demand_stall_ms = self.max_demand_stall_ms.max(stall_ms);
        let yield_frames = (stall_ms / 16).clamp(15, 180);
        self.yield_until_frame = self.yield_until_frame.max(now_frame.saturating_add(yield_frames));
    }

    /// Whether preload/background compilation should currently yield to demand stalls.
    pub fn demand_yield_active(&self, now_frame: u64) -> bool {
        now_frame < self.yield_until_frame
    }

    pub fn demand_stalls_count(&self) -> u64 {
        self.demand_stalls
    }

    pub fn max_demand_stall_ms(&self) -> u64 {
        self.max_demand_stall_ms
    }

    /// Enqueues a compile key, deduplicating in-flight/queued keys and promoting
    /// priority when a `DrawCritical` caller requests an already-queued item.
    pub fn submit(&mut self, key: String, prio: CompilePriority) -> bool {
        if self.in_flight.contains(&key) {
            self.deduped = self.deduped.saturating_add(1);
            return false;
        }
        if let Some(&existing) = self.queued_prio.get(&key) {
            self.deduped = self.deduped.saturating_add(1);
            if prio < existing {
                self.queued_prio.insert(key.clone(), prio);
                self.queues[prio as usize].push_back(key);
            }
            return false;
        }
        self.queued_prio.insert(key.clone(), prio);
        self.queues[prio as usize].push_back(key);
        true
    }

    /// Pops the highest-priority job allowed under current RAM headroom.
    ///
    /// `ram_free_mb == None` means RAM query is unavailable (unknown), so we
    /// never mistake unknown for zero; we still allow critical and bounded work.
    pub fn next_job(&mut self, ram_free_mb: Option<u32>, presentation_busy: bool) -> Option<(String, CompilePriority)> {
        let ram_low = ram_free_mb.is_some_and(|free| free < self.ram_floor_mb);
        for (idx, q) in self.queues.iter_mut().enumerate() {
            let prio = match idx {
                0 => CompilePriority::DrawCritical,
                1 => CompilePriority::Preload,
                _ => CompilePriority::Background,
            };
            if prio != CompilePriority::DrawCritical && (ram_low || (presentation_busy && prio == CompilePriority::Background)) {
                if !q.is_empty() && ram_low {
                    self.ram_deferred = self.ram_deferred.saturating_add(1);
                }
                continue;
            }
            while let Some(key) = q.pop_front() {
                if let Some(&current) = self.queued_prio.get(&key)
                    && current == prio
                {
                    self.queued_prio.remove(&key);
                    self.in_flight.insert(key.clone());
                    return Some((key, prio));
                }
            }
        }
        None
    }

    /// Marks a job complete so it leaves `in_flight`.
    pub fn finish(&mut self, key: &str) {
        self.in_flight.remove(key);
    }

    pub fn deduped_count(&self) -> u64 {
        self.deduped
    }

    pub fn ram_deferred_count(&self) -> u64 {
        self.ram_deferred
    }
}

/// Writes `bytes` to `target` atomically via a sibling temporary file, syncing
/// before rename and removing the temporary file if writing or renaming fails.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cache-entry");
    let tmp = parent.join(format!(".{name}.tmp-{}", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(fmt: u32, driver: &str) -> CacheIdentity {
        CacheIdentity {
            format_version: fmt,
            compiler_version: "dxc-1.8".into(),
            config_digest: "abc123".into(),
            adapter_vendor: 0x10de,
            adapter_arch: "ampere".into(),
            driver_version: driver.into(),
        }
    }

    #[test]
    fn compatibility_preserves_legacy_formats_and_rejects_mismatches() {
        let cur = id(5, "621.47");
        assert_eq!(validate_compatibility(&id(5, "621.47"), &cur, &[4]), CompatVerdict::ExactMatch);
        assert_eq!(validate_compatibility(&id(4, "621.47"), &cur, &[4]), CompatVerdict::LegacyCompatible);
        assert!(matches!(validate_compatibility(&id(3, "621.47"), &cur, &[4]), CompatVerdict::Incompatible(_)));
        assert!(matches!(validate_compatibility(&id(5, "620.00"), &cur, &[4]), CompatVerdict::Incompatible(_)));
        let mut other_gpu = cur.clone();
        other_gpu.adapter_vendor = 0x1002;
        assert!(matches!(validate_compatibility(&other_gpu, &cur, &[4]), CompatVerdict::Incompatible(_)));
    }

    #[test]
    fn scheduler_dedups_promotes_critical_and_guards_ram_floor() {
        let mut s = CompileScheduler::new(4_096);
        assert!(s.submit("k_bg".into(), CompilePriority::Background));
        assert!(s.submit("k_pre".into(), CompilePriority::Preload));
        assert!(!s.submit("k_pre".into(), CompilePriority::Preload));
        assert!(!s.submit("k_bg".into(), CompilePriority::DrawCritical)); // promoted!
        assert_eq!(s.deduped_count(), 2);

        // Below RAM floor: only DrawCritical proceeds, Preload deferred.
        assert_eq!(s.next_job(Some(3_500), true), Some(("k_bg".into(), CompilePriority::DrawCritical)));
        assert_eq!(s.next_job(Some(3_500), true), None);
        assert!(s.ram_deferred_count() >= 1);

        // Duplicate while in_flight is ignored.
        assert!(!s.submit("k_bg".into(), CompilePriority::DrawCritical));
        s.finish("k_bg");

        // Unknown RAM (None) does not block Preload when presentation is idle.
        assert_eq!(s.next_job(None, false), Some(("k_pre".into(), CompilePriority::Preload)));
    }

    #[test]
    fn health_tracker_quarantines_and_recovers_selectively_with_atomic_write() {
        let mut h = CacheHealthTracker::default();
        let good = b"synthetic-dxil-payload";
        let sum = fnv1a_64(good);
        assert_eq!(h.check_payload("a", good, 4, sum), EntryHealth::Valid);
        assert_eq!(h.check_payload("b", b"x", 4, sum), EntryHealth::Truncated);
        assert_eq!(h.check_payload("c", b"bad-checksum-bytes", 4, sum), EntryHealth::CorruptChecksum);
        assert!(h.is_quarantined("b") && h.is_quarantined("c") && !h.is_quarantined("a"));
        assert_eq!(h.corrupted_count(), 2);

        let dir = std::env::temp_dir().join(format!("exjin-shader-atomic-{}", std::process::id()));
        let target = dir.join("entry.bin");
        write_atomic(&target, good).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), good);
        h.mark_recovered("b");
        assert!(!h.is_quarantined("b"));
        assert_eq!(h.recovered_count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn demand_stall_triggers_bounded_yield_without_starving_preloads() {
        let mut s = CompileScheduler::new(4_096);
        s.note_demand_stall(20, 100);
        assert!(!s.demand_yield_active(100));
        s.note_demand_stall(918, 100);
        assert_eq!(s.demand_stalls_count(), 1);
        assert_eq!(s.max_demand_stall_ms(), 918);
        assert!(s.demand_yield_active(120));
        assert!(!s.demand_yield_active(200));
    }
}
