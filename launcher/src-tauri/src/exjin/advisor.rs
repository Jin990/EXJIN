// SPDX-License-Identifier: GPL-3.0-or-later
//! Native system & hardware snapshot collector for EXJIN Hardware Advisor
//! (Antigravity_FK, v0.1.10).
//!
//! Reports real measured values where the OS exposes them and returns `None`
//! (`null` in JSON) whenever a metric is unavailable — never fabricates data.

use std::path::Path;

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuTopologySnapshot {
    pub logical_cores: usize,
    pub p_cores: Option<u32>,
    pub e_cores: Option<u32>,
    pub hybrid_detected: bool,
    pub source: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMemorySnapshot {
    pub ram_total_bytes: Option<u64>,
    pub ram_available_bytes: Option<u64>,
    pub commit_total_bytes: Option<u64>,
    pub commit_used_bytes: Option<u64>,
    pub commit_pressure_pct: Option<f32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSnapshot {
    pub path: String,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemAdvisorSnapshot {
    pub schema: &'static str,
    pub gpu_name: Option<String>,
    pub gpu_arch: String,
    pub vendor_id: Option<u32>,
    pub driver_version: Option<String>,
    pub dedicated_vram_bytes: Option<u64>,
    /// Populated only when reported by the OS/driver; never conflated with dedicated VRAM.
    pub shared_gpu_memory_bytes: Option<u64>,
    pub driver_reported_budget_bytes: Option<u64>,
    pub cpu: CpuTopologySnapshot,
    pub memory: SystemMemorySnapshot,
    pub cache_storage: Option<StorageSnapshot>,
    pub game_storage: Option<StorageSnapshot>,
    pub tier_hint: &'static str,
    pub evidence: &'static str,
}

#[cfg(target_os = "linux")]
pub fn detect_cpu_topology(logical_cores: usize) -> CpuTopologySnapshot {
    // Intel hybrid Linux kernels expose core/atom CPU lists under /sys/devices/.
    let read_list_count = |p: &str| -> Option<u32> {
        let s = std::fs::read_to_string(p).ok()?;
        let mut count = 0u32;
        for part in s.trim().split(',') {
            let part = part.trim();
            if part.is_empty() { continue; }
            if let Some((a, b)) = part.split_once('-') {
                let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
                if b >= a { count += b - a + 1; }
            } else if part.parse::<u32>().is_ok() {
                count += 1;
            }
        }
        (count > 0).then_some(count)
    };
    let p_cores = read_list_count("/sys/devices/cpu_core/cpus");
    let e_cores = read_list_count("/sys/devices/cpu_atom/cpus");
    let hybrid = p_cores.is_some() && e_cores.is_some();
    CpuTopologySnapshot {
        logical_cores,
        p_cores,
        e_cores,
        hybrid_detected: hybrid,
        source: if hybrid { "linux-sysfs-hybrid" } else { "os-logical-count" },
    }
}

#[cfg(target_os = "windows")]
pub fn detect_cpu_topology(logical_cores: usize) -> CpuTopologySnapshot {
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, RelationProcessorCore,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };
    unsafe {
        let mut len: u32 = 0;
        let _ = GetLogicalProcessorInformationEx(RelationProcessorCore, None, &mut len);
        if len == 0 {
            return CpuTopologySnapshot {
                logical_cores,
                p_cores: None,
                e_cores: None,
                hybrid_detected: false,
                source: "os-logical-count",
            };
        }
        let mut buf = vec![0u8; len as usize];
        if GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut len,
        )
        .is_err()
        {
            return CpuTopologySnapshot {
                logical_cores,
                p_cores: None,
                e_cores: None,
                hybrid_detected: false,
                source: "os-logical-count",
            };
        }
        let mut eff_classes: Vec<u8> = Vec::new();
        let mut offset = 0usize;
        while offset + std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() <= len as usize {
            let entry = &*(buf.as_ptr().add(offset) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
            if entry.Size == 0 {
                break;
            }
            if entry.Relationship == RelationProcessorCore {
                eff_classes.push(entry.Anonymous.Processor.EfficiencyClass);
            }
            offset += entry.Size as usize;
        }
        let max_c = eff_classes.iter().copied().max().unwrap_or(0);
        let min_c = eff_classes.iter().copied().min().unwrap_or(0);
        if max_c > min_c {
            let p = eff_classes.iter().filter(|&&c| c == max_c).count() as u32;
            let e = eff_classes.iter().filter(|&&c| c == min_c).count() as u32;
            CpuTopologySnapshot {
                logical_cores,
                p_cores: Some(p),
                e_cores: Some(e),
                hybrid_detected: true,
                source: "windows-efficiency-class",
            }
        } else {
            CpuTopologySnapshot {
                logical_cores,
                p_cores: Some(eff_classes.len() as u32),
                e_cores: Some(0),
                hybrid_detected: false,
                source: "windows-core-count",
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn detect_cpu_topology(logical_cores: usize) -> CpuTopologySnapshot {
    CpuTopologySnapshot {
        logical_cores,
        p_cores: None,
        e_cores: None,
        hybrid_detected: false,
        source: "os-logical-count",
    }
}

#[cfg(target_os = "linux")]
pub fn detect_system_memory() -> SystemMemorySnapshot {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = |key: &str| -> Option<u64> {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|n| n.parse::<u64>().ok())
            .map(|v| v * 1024)
    };
    let ram_total = kb("MemTotal:");
    let ram_avail = kb("MemAvailable:");
    let commit_limit = kb("CommitLimit:");
    let committed = kb("Committed_AS:");
    let pressure = match (committed, commit_limit) {
        (Some(used), Some(total)) if total > 0 => Some(((used as f64 / total as f64) * 100.0) as f32),
        _ => None,
    };
    SystemMemorySnapshot {
        ram_total_bytes: ram_total,
        ram_available_bytes: ram_avail,
        commit_total_bytes: commit_limit,
        commit_used_bytes: committed,
        commit_pressure_pct: pressure,
    }
}

#[cfg(target_os = "windows")]
pub fn detect_system_memory() -> SystemMemorySnapshot {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status).is_ok() {
            let commit_total = status.ullTotalPageFile;
            let commit_used = commit_total.saturating_sub(status.ullAvailPageFile);
            let pressure = if commit_total > 0 {
                Some(((commit_used as f64 / commit_total as f64) * 100.0) as f32)
            } else {
                None
            };
            SystemMemorySnapshot {
                ram_total_bytes: Some(status.ullTotalPhys),
                ram_available_bytes: Some(status.ullAvailPhys),
                commit_total_bytes: Some(commit_total),
                commit_used_bytes: Some(commit_used),
                commit_pressure_pct: pressure,
            }
        } else {
            SystemMemorySnapshot {
                ram_total_bytes: None,
                ram_available_bytes: None,
                commit_total_bytes: None,
                commit_used_bytes: None,
                commit_pressure_pct: None,
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn detect_system_memory() -> SystemMemorySnapshot {
    SystemMemorySnapshot {
        ram_total_bytes: None,
        ram_available_bytes: None,
        commit_total_bytes: None,
        commit_used_bytes: None,
        commit_pressure_pct: None,
    }
}

#[cfg(target_os = "linux")]
pub fn detect_storage(path: &Path) -> Option<StorageSnapshot> {
    if !path.exists() {
        return None;
    }
    let stat = rustix::fs::statvfs(path).ok()?;
    let frsize = stat.f_frsize;
    Some(StorageSnapshot {
        path: path.display().to_string(),
        total_bytes: Some(stat.f_blocks.saturating_mul(frsize)),
        free_bytes: Some(stat.f_bavail.saturating_mul(frsize)),
    })
}

#[cfg(target_os = "windows")]
pub fn detect_storage(path: &Path) -> Option<StorageSnapshot> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    if !path.exists() {
        return None;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free_avail = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total),
            Some(&mut total_free),
        )
        .ok()?;
    }
    Some(StorageSnapshot {
        path: path.display().to_string(),
        total_bytes: Some(total),
        free_bytes: Some(free_avail),
    })
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn detect_storage(_path: &Path) -> Option<StorageSnapshot> {
    None
}

pub fn classify_tier(dedicated_vram_bytes: Option<u64>) -> (&'static str, &'static str) {
    let Some(bytes) = dedicated_vram_bytes else {
        return ("unknown", "unknown");
    };
    let gib = bytes as f64 / (1u64 << 30) as f64;
    if gib < 5.0 {
        ("low-end", "untested-starting-point")
    } else if gib < 7.0 {
        ("mid-range-6gb", "owner-control-baseline")
    } else if gib < 10.5 {
        ("mid-range", "untested-starting-point")
    } else {
        ("high-end", "untested-starting-point")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_tiers_honestly_and_reads_host_memory_storage() {
        assert_eq!(classify_tier(None), ("unknown", "unknown"));
        assert_eq!(classify_tier(Some(4 * (1u64 << 30))), ("low-end", "untested-starting-point"));
        assert_eq!(classify_tier(Some(6 * (1u64 << 30))), ("mid-range-6gb", "owner-control-baseline"));
        assert_eq!(classify_tier(Some(12 * (1u64 << 30))), ("high-end", "untested-starting-point"));

        let cpu = detect_cpu_topology(8);
        assert_eq!(cpu.logical_cores, 8);
        let mem = detect_system_memory();
        if cfg!(target_os = "linux") {
            assert!(mem.ram_total_bytes.unwrap_or(0) > 0);
        }
    }
}
