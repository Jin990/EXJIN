// SPDX-License-Identifier: GPL-3.0-or-later
//! EXJIN optional lighting shader-variant registry and cache-identity isolator
//! (Antigravity_FK, v0.1.15).
//!
//! Guarantees:
//! - Original scene lighting (`1.0` for all channels) yields `LightingVariantKey::Original`
//!   (`None` digest extension), leaving all pinned `v0.7.2` shader/pipeline cache keys
//!   100% byte-identical.
//! - Non-default intensity overrides require BOTH:
//!   1. A Windows DXC + `dxil.dll` validated manifest entry (`Verified`) with matching SHA-256.
//!   2. A distinct domain-separated BLAKE3 cache-key digest so optional variants never collide
//!      with original cached translations.
//! - `lens_flares_screen_res_div_exponent` (buffer resolution shift) is strictly excluded from
//!   this intensity contract and never substituted for `lens_flare_intensity`.

/// Canonical optional lighting intensity control identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LightingControlId {
    BloomIntensity,
    GlareIntensity,
    LensFlareIntensity,
    LightScatteringIntensity,
    VolumetricFogIntensity,
}

impl LightingControlId {
    pub const ALL: [Self; 5] = [
        Self::BloomIntensity,
        Self::GlareIntensity,
        Self::LensFlareIntensity,
        Self::LightScatteringIntensity,
        Self::VolumetricFogIntensity,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::BloomIntensity => "bloom_intensity",
            Self::GlareIntensity => "glare_intensity",
            Self::LensFlareIntensity => "lens_flare_intensity",
            Self::LightScatteringIntensity => "light_scattering_intensity",
            Self::VolumetricFogIntensity => "volumetric_fog_intensity",
        }
    }
}

/// Requested per-channel multipliers (`1.0` = untouched original rendering).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingIntensities {
    pub bloom: f32,
    pub glare: f32,
    pub lens_flare: f32,
    pub light_scattering: f32,
    pub volumetric_fog: f32,
}

impl Default for LightingIntensities {
    fn default() -> Self {
        Self::ORIGINAL
    }
}

impl LightingIntensities {
    pub const ORIGINAL: Self = Self {
        bloom: 1.0,
        glare: 1.0,
        lens_flare: 1.0,
        light_scattering: 1.0,
        volumetric_fog: 1.0,
    };

    /// Clamps finite inputs to `[0.0, 1.5]`; non-finite inputs fall back to `1.0`.
    pub fn sanitized(self) -> Self {
        let clamp = |v: f32| if v.is_finite() { v.clamp(0.0, 1.5) } else { 1.0 };
        Self {
            bloom: clamp(self.bloom),
            glare: clamp(self.glare),
            lens_flare: clamp(self.lens_flare),
            light_scattering: clamp(self.light_scattering),
            volumetric_fog: clamp(self.volumetric_fog),
        }
    }

    pub fn is_original(self) -> bool {
        let s = self.sanitized();
        const EPS: f32 = 1e-4;
        (s.bloom - 1.0).abs() < EPS
            && (s.glare - 1.0).abs() < EPS
            && (s.lens_flare - 1.0).abs() < EPS
            && (s.light_scattering - 1.0).abs() < EPS
            && (s.volumetric_fog - 1.0).abs() < EPS
    }

    pub fn value_for(self, id: LightingControlId) -> f32 {
        let s = self.sanitized();
        match id {
            LightingControlId::BloomIntensity => s.bloom,
            LightingControlId::GlareIntensity => s.glare,
            LightingControlId::LensFlareIntensity => s.lens_flare,
            LightingControlId::LightScatteringIntensity => s.light_scattering,
            LightingControlId::VolumetricFogIntensity => s.volumetric_fog,
        }
    }
}

/// Verification status of an optional DXC-validated lighting shader variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariantStatus {
    /// No verified DXC + `dxil.dll` validated shader variant manifest present.
    Unverified,
    /// Compiled with pinned DXC, validated by `dxil.dll`, and SHA-256 verified.
    Verified,
    /// Manifest present but hash/version/signature check failed; fallback to original.
    Rejected,
}

/// Metadata required before an optional lighting shader variant may activate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantManifestEntry {
    pub control: LightingControlId,
    pub source_container_hash: String,
    pub dxc_version: String,
    pub dxil_validated: bool,
    pub variant_sha256: String,
}

/// Computes an isolated shader-cache sub-key when non-default intensities are active.
/// Returns `None` when all intensities are `Original` (`1.0`), preserving `v0.7.2`
/// cache keys byte-for-byte.
pub fn variant_cache_key(base_rules: [u8; 32], intensities: LightingIntensities, verified: bool) -> Option<[u8; 32]> {
    if !verified || intensities.is_original() {
        return None;
    }
    let s = intensities.sanitized();
    let quant = |v: f32| (v * 100.0).round() as u16;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"exjin-lighting-variant-v1");
    hasher.update(&base_rules);
    for id in LightingControlId::ALL {
        hasher.update(id.key().as_bytes());
        hasher.update(&quant(s.value_for(id)).to_le_bytes());
    }
    Some(*hasher.finalize().as_bytes())
}

/// Strictly validates a variant manifest entry before allowing non-default intensity overrides.
pub fn verify_variant_entry(
    entry: Option<&VariantManifestEntry>,
    expected_container_hash: &str,
    expected_sha256: &str,
) -> VariantStatus {
    let Some(e) = entry else {
        return VariantStatus::Unverified;
    };
    let sha_ok = e.variant_sha256.len() == 64
        && e.variant_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && e.variant_sha256.eq_ignore_ascii_case(expected_sha256);
    if e.dxil_validated
        && !e.dxc_version.trim().is_empty()
        && !expected_container_hash.is_empty()
        && e.source_container_hash.eq_ignore_ascii_case(expected_container_hash)
        && sha_ok
    {
        VariantStatus::Verified
    } else {
        VariantStatus::Rejected
    }
}

/// Returns whether a lighting intensity control may be exposed interactively right now.
/// In v0.1.15 without Windows DXC-validated shader containers, this strictly returns `false`.
pub fn is_control_verified(entry: Option<&VariantManifestEntry>, expected_container_hash: &str, expected_sha256: &str) -> bool {
    verify_variant_entry(entry, expected_container_hash, expected_sha256) == VariantStatus::Verified
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_intensities_keep_cache_keys_untouched() {
        let base = [0x5Au8; 32];
        assert_eq!(variant_cache_key(base, LightingIntensities::ORIGINAL, false), None);
        assert_eq!(variant_cache_key(base, LightingIntensities::ORIGINAL, true), None);
        let non_default = LightingIntensities { bloom: 0.5, ..LightingIntensities::ORIGINAL };
        // Unverified variants must NEVER alter cache keys.
        assert_eq!(variant_cache_key(base, non_default, false), None);
        // Verified non-default variants produce distinct isolated keys.
        let k_half = variant_cache_key(base, non_default, true).expect("isolated key");
        let k_low = variant_cache_key(base, LightingIntensities { bloom: 0.25, ..LightingIntensities::ORIGINAL }, true).expect("isolated key");
        assert_ne!(k_half, base);
        assert_ne!(k_half, k_low);
    }

    #[test]
    fn variant_manifest_requires_dxil_validation_and_matching_hashes() {
        let valid_sha = "a".repeat(64);
        let entry = VariantManifestEntry {
            control: LightingControlId::BloomIntensity,
            source_container_hash: "deadbeef".into(),
            dxc_version: "1.8.2405".into(),
            dxil_validated: true,
            variant_sha256: valid_sha.clone(),
        };
        assert_eq!(verify_variant_entry(None, "deadbeef", &valid_sha), VariantStatus::Unverified);
        assert_eq!(verify_variant_entry(Some(&entry), "deadbeef", &valid_sha), VariantStatus::Verified);
        assert_eq!(verify_variant_entry(Some(&entry), "other", &valid_sha), VariantStatus::Rejected);
        let unvalidated = VariantManifestEntry { dxil_validated: false, ..entry.clone() };
        assert_eq!(verify_variant_entry(Some(&unvalidated), "deadbeef", &valid_sha), VariantStatus::Rejected);
        assert!(!is_control_verified(Some(&unvalidated), "deadbeef", &valid_sha));
    }
}
