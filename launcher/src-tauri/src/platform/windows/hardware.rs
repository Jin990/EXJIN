use crate::hardware::{AdditionalAdapter, Hardware, architecture};
#[cfg(test)]
#[path = "../linux/hardware.rs"]
mod linux_tests;

pub(super) struct Adapter {
    pub(super) luid: windows::Win32::Foundation::LUID,
    pub gpu: String,
    pub vendor: u32,
    pub vram: usize,
    pub umd: Option<u64>,
}

// Mirror the runtime's DXGI ordering and hardware filter. If the preferred
// enumeration is unavailable or empty, sort the basic list by dedicated VRAM.
pub(super) fn adapters() -> Vec<Adapter> {
    use windows::{
        Win32::Graphics::Dxgi::{
            CreateDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
            DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, IDXGIAdapter1, IDXGIDevice,
            IDXGIFactory4, IDXGIFactory6,
        },
        core::Interface,
    };

    // SAFETY: DXGI owns the adapter handles and fills the descriptor and UMD version.
    unsafe {
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)) else {
            return Vec::new();
        };
        let preferred = factory.cast::<IDXGIFactory6>().ok();
        let enumerate = |high: bool| {
            (0..)
                .map_while(|index| {
                    if let Some(f) = preferred.as_ref().filter(|_| high) {
                        f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok()
                    } else {
                        factory.EnumAdapters1(index).ok()
                    }
                })
                .filter_map(|device| {
                    let desc = device.GetDesc1().ok()?;
                    if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                        || (desc.VendorId, desc.DeviceId) == (0x1414, 0x8c)
                    {
                        return None;
                    }
                    // Never borrow another card's version when this query fails.
                    let umd = device.CheckInterfaceSupport(&IDXGIDevice::IID)
                        .ok().filter(|v| *v > 0).map(|v| v as u64);
                    Some(Adapter {
                        luid: desc.AdapterLuid,
                        gpu: String::from_utf16_lossy(&desc.Description)
                            .trim_end_matches('\0').to_owned(),
                        vendor: desc.VendorId,
                        vram: desc.DedicatedVideoMemory,
                        umd,
                    })
                })
                .collect::<Vec<_>>()
        };
        let mut cards = if preferred.is_some() { enumerate(true) } else { Vec::new() };
        if cards.is_empty() {
            cards = enumerate(false);
            cards.sort_by_key(|card| std::cmp::Reverse(card.vram));
        }
        cards
    }
}

/// The host chooses the first usable discrete adapter in DXGI order, otherwise
/// the first usable integrated adapter. Keep the unsupported first card only
/// for PC Setup diagnostics, never for claiming GPU capabilities.
pub(super) fn host_selection(
    adapters: &[Adapter],
    mut fit: impl FnMut(&Adapter) -> super::dxr::HostFit,
) -> Option<(usize, bool)> {
    use super::dxr::HostFit;
    let mut integrated = None;
    for (index, card) in adapters.iter().enumerate() {
        match fit(card) {
            HostFit::Discrete => return Some((index, true)),
            HostFit::Integrated if integrated.is_none() => integrated = Some(index),
            _ => {}
        }
    }
    integrated.map(|index| (index, true))
        .or_else(|| (!adapters.is_empty()).then_some((0, false)))
}

pub fn detect() -> Hardware {
    detect_for_runner(None)
}

pub(crate) fn detect_for_runner(runner: Option<&std::path::Path>) -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: ntdll fills the sized version structure.
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    let sibling = std::env::current_exe().ok();
    let agility = runner.filter(|path| crate::config::validate_path("larpExe", path).is_ok())
        .or(sibling.as_deref()).and_then(super::dxr::agility_dir);
    let cards = adapters();
    let selected = host_selection(&cards, |card| {
        super::dxr::host_fit((card.luid.LowPart, card.luid.HighPart), agility.as_deref())
    });
    let mut hw = describe(cards, selected.filter(|&(_, usable)| usable).map(|(index, _)| index), os);
    (hw.display_width, hw.display_height) = super::primary_display().unzip();
    hw
}

fn describe(mut cards: Vec<Adapter>, selected: Option<usize>, os: String) -> Hardware {
    let primary = selected.map(|index| cards.remove(index));
    let (driver, driver_version) = primary.as_ref().map(driver_versions).unwrap_or_default();
    let additional_adapters = cards.into_iter()
        .map(|card| AdditionalAdapter {
            driver_version: driver_versions(&card).1,
            gpu: card.gpu,
            vram_bytes: card.vram,
        })
        .collect();
    Hardware {
        driver,
        driver_version,
        additional_adapters,
        memory_modules: crate::memory::detect().to_vec(),
        arch: architecture(primary.as_ref().map(|card| card.gpu.as_str())),
        vendor_id: primary.as_ref().map(|card| card.vendor),
        vram_bytes: primary.as_ref().map(|card| card.vram),
        gpu: primary.map(|card| card.gpu),
        display_width: None,
        display_height: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
    }
}

// Preserve the legacy driver label alongside the full version for triage.
fn driver_versions(card: &Adapter) -> (Option<String>, Option<String>) {
    let Some(version) = card.umd.filter(|v| *v != 0) else {
        return (None, None);
    };
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (version >> shift) & 0xffffu64);
    let raw = format!("{a}.{b}.{c}.{d}");
    if card.vendor == 0x10de
        && let Some((major, minor)) = super::checks::nvidia_version(version)
    {
        let label = format!("{major}.{minor:02}");
        return (Some(label.clone()), Some(format!("{raw} (NVIDIA {label})")));
    }
    (Some(format!("UMD {raw}")), Some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: u32, umd: Option<u64>) -> Adapter {
        Adapter {
            luid: Default::default(),
            gpu: format!("GPU {vendor:x}"),
            vendor,
            vram: 8 << 30,
            umd,
        }
    }

    #[test]
    fn nvidia_keeps_the_umd_and_pads_the_release_number() {
        for (c, d, expected) in [
            (15, 7242, "572.42"),
            (15, 7205, "572.05"),
            (16, 7, "600.07"),
            (16, 0, "600.00"),
        ] {
            let umd = (32u64 << 48) | (c << 16) | d;
            let (label, full) = driver_versions(&card(0x10de, Some(umd)));
            assert_eq!(label.as_deref(), Some(expected));
            assert_eq!(full.unwrap(), format!("32.0.{c}.{d} (NVIDIA {expected})"));
        }
    }

    #[test]
    fn other_vendors_and_nonstandard_nvidia_versions_keep_only_the_raw_version() {
        for (vendor, c, d) in [
            (0x1002, 21001, 9024),
            (0x8086, 101, 6559),
            (0xffff, 15, 7242),
            (0x10de, 15, 10000),
            (0x10de, 0, 42),
            (0x10de, 10, 0),
        ] {
            let umd = (32u64 << 48) | (1 << 32) | (c << 16) | d;
            let (label, full) = driver_versions(&card(vendor, Some(umd)));
            assert_eq!(full.unwrap(), format!("32.1.{c}.{d}"));
            assert_eq!(label.unwrap(), format!("UMD 32.1.{c}.{d}"));
        }
    }

    #[test]
    fn hybrid_info_and_optimizer_receive_the_usable_discrete_card() {
        use super::super::dxr::HostFit::{Discrete, Integrated, Unusable};
        for (vendor, name, arch) in [
            (0x10de, "NVIDIA GeForce RTX 3050 6GB Laptop GPU", "ampere"),
            (0x1002, "AMD Radeon RX 7600", "rdna3"),
            (0x8086, "Intel Arc A770", "arc"),
        ] {
            let mut integrated = card(0x8086, None);
            integrated.gpu = "Intel UHD Graphics".into();
            integrated.vram = 128 << 20;
            integrated.luid.LowPart = 1;
            let mut discrete = card(vendor, Some((32u64 << 48) | (16 << 16) | 2147));
            discrete.gpu = name.into();
            discrete.vram = 6 << 30;
            discrete.luid.LowPart = 2;
            let cards = vec![integrated, discrete];
            let pick = host_selection(&cards, |c| if c.luid.LowPart == 1 { Integrated } else { Discrete });
            assert_eq!(pick, Some((1, true)));
            assert_eq!(host_selection(&cards, |_| Unusable), Some((0, false)));
            let hw = describe(cards, pick.filter(|&(_, usable)| usable).map(|(index, _)| index), "Windows".into());
            assert_eq!(hw.gpu.as_deref(), Some(name));
            assert_eq!(hw.vendor_id, Some(vendor));
            assert_eq!(hw.arch, arch);
            assert_eq!(hw.vram_bytes, Some(6 << 30));
            assert_eq!(hw.additional_adapters.len(), 1);
            assert_eq!(hw.additional_adapters[0].gpu, "Intel UHD Graphics");
            if vendor == 0x10de {
                assert_eq!(hw.driver.as_deref(), Some("621.47"));
            }
        }
    }

    #[test]
    fn no_usable_adapter_does_not_advertise_unsupported_features() {
        use super::super::dxr::HostFit::Unusable;
        let cards = vec![card(0x10de, None)];
        let selected = host_selection(&cards, |_| Unusable);
        let hw = describe(cards, selected.filter(|&(_, usable)| usable).map(|(index, _)| index), "Windows".into());
        assert!(hw.gpu.is_none() && hw.vendor_id.is_none() && hw.vram_bytes.is_none());
        assert_eq!(hw.additional_adapters.len(), 1);
        assert_eq!(host_selection(&[], |_| Unusable), None);
    }

    #[test]
    fn unavailable_versions_stay_with_their_own_adapter() {
        let hw = describe(
            vec![
                card(0x1002, None),
                card(0x10de, Some((32u64 << 48) | (15 << 16) | 7242)),
                card(0x8086, Some(0)),
            ],
            Some(0),
            "Windows".into(),
        );
        assert_eq!(hw.vendor_id, Some(0x1002));
        assert_eq!(hw.gpu.as_deref(), Some("GPU 1002"));
        assert!(hw.driver.is_none() && hw.driver_version.is_none());
        assert_eq!(hw.additional_adapters.len(), 2);
        assert_eq!(hw.additional_adapters[0].gpu, "GPU 10de");
        assert_eq!(
            hw.additional_adapters[0].driver_version.as_deref(),
            Some("32.0.15.7242 (NVIDIA 572.42)")
        );
        assert!(hw.additional_adapters[1].driver_version.is_none());
        let empty = describe(vec![], None, "Windows".into());
        assert!(empty.gpu.is_none() && empty.driver_version.is_none());
    }
}
