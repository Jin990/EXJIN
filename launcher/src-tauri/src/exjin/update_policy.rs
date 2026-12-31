// SPDX-License-Identifier: GPL-3.0-or-later
//! Native Rust enforcement of EXJIN update security policy (Antigravity_FK, v0.1.10).
//!
//! Ensures official-repository pinning, HTTPS-only CDN redirects, explicit beta
//! channel opt-in, strict SHA-256 manifest parsing, optional attestation URL
//! verification, and preservation of user data/caches are enforced in Rust,
//! not solely in TypeScript.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const OFFICIAL_REPO: &str = "Jin990/EXJIN";
pub const OFFICIAL_API_REPO: &str = "repos/Jin990/EXJIN";
pub const OFFICIAL_RELEASE_PAGE: &str = "https://github.com/Jin990/EXJIN/releases";
pub const OFFICIAL_ATTESTATIONS_PREFIX: &str = "https://github.com/Jin990/EXJIN/attestations/";
pub const ALLOWED_CDN_HOSTS: &[&str] = &[
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];
pub const MAX_REDIRECT_HOPS: usize = 3;
pub const MAX_RELEASE_BYTES: u64 = 256 * 1024 * 1024;
pub const PRESERVED_PATHS: &[&str] = &[
    "settings.ini",
    "launcher-config.json",
    "exjin-prefs.json",
    "profiles/",
    "saves/",
    "shaders/cache/",
    "pipeline_cache/",
    "mods/",
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePolicySnapshot {
    pub official_repository: &'static str,
    pub release_page: &'static str,
    pub allowed_cdn_hosts: &'static [&'static str],
    pub max_redirect_hops: usize,
    pub max_release_bytes: u64,
    pub beta_requires_opt_in: bool,
    pub checksum_required: bool,
    pub attestation_prefix: &'static str,
    pub preserved_paths: &'static [&'static str],
}

pub fn snapshot() -> UpdatePolicySnapshot {
    UpdatePolicySnapshot {
        official_repository: OFFICIAL_REPO,
        release_page: OFFICIAL_RELEASE_PAGE,
        allowed_cdn_hosts: ALLOWED_CDN_HOSTS,
        max_redirect_hops: MAX_REDIRECT_HOPS,
        max_release_bytes: MAX_RELEASE_BYTES,
        beta_requires_opt_in: true,
        checksum_required: true,
        attestation_prefix: OFFICIAL_ATTESTATIONS_PREFIX,
        preserved_paths: PRESERVED_PATHS,
    }
}

/// Rejects prerelease tags unless `channel == UpdateChannel::Beta` AND
/// `allow_beta_opt_in == true`.
pub fn is_channel_allowed(
    is_prerelease: bool,
    is_draft: bool,
    channel: UpdateChannel,
    allow_beta_opt_in: bool,
) -> bool {
    if is_draft {
        return false;
    }
    if is_prerelease {
        return channel == UpdateChannel::Beta && allow_beta_opt_in;
    }
    true
}

/// Validates a stable (`vX.Y.Z`) or opt-in beta (`vX.Y.Z-(alpha|beta|rc).N`) tag.
pub fn is_valid_channel_tag(tag: &str, allow_beta: bool) -> bool {
    let Some(rest) = tag.strip_prefix('v') else {
        return false;
    };
    let (core, pre) = match rest.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (rest, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    match pre {
        None => true,
        Some(p) if allow_beta => {
            let Some((kind, num)) = p.split_once('.') else {
                return false;
            };
            matches!(kind, "alpha" | "beta" | "rc")
                && !num.is_empty()
                && num.bytes().all(|b| b.is_ascii_digit())
        }
        Some(_) => false,
    }
}

/// Validates an optional GitHub build attestation URL strictly against `Jin990/EXJIN`.
pub fn is_valid_attestation_url(raw: &str) -> bool {
    let Some(suffix) = raw.strip_prefix(OFFICIAL_ATTESTATIONS_PREFIX) else {
        return false;
    };
    !suffix.is_empty()
        && !suffix.contains("..")
        && !suffix.contains('@')
        && !suffix.contains('?')
        && !suffix.contains('#')
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/'))
}

/// Strictly parses a GNU `SHA256SUMS.txt` manifest and rejects duplicate entries.
pub fn parse_strict_sha256(manifest: &str, expected_file: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut iter = line.split_whitespace();
        let (Some(hash), Some(raw_name)) = (iter.next(), iter.next()) else {
            continue;
        };
        if iter.next().is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let clean = raw_name.strip_prefix('*').unwrap_or(raw_name);
        let clean = clean.strip_prefix("./").unwrap_or(clean);
        if clean == expected_file {
            if found.is_some() {
                return None; // duplicate entry rejected
            }
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found
}

/// Verifies raw bytes against an expected lowercase/uppercase 64-hex SHA-256 string.
pub fn verify_bytes_sha256(bytes: &[u8], expected_hex: &str) -> bool {
    if expected_hex.len() != 64 || !expected_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let digest = Sha256::digest(bytes);
    let actual = format!("{digest:x}");
    actual == expected_hex.to_ascii_lowercase()
}

/// Rejects rollback when user consent was not explicitly recorded or tag matches current.
pub fn validate_rollback_request(current_version: &str, target_tag: &str, user_confirmed: bool) -> Result<(), &'static str> {
    if !user_confirmed {
        return Err("Rollback requires explicit user confirmation");
    }
    if !is_valid_channel_tag(target_tag, false) {
        return Err("Rollback target must be a stable version tag (vX.Y.Z)");
    }
    let target_ver = target_tag.strip_prefix('v').unwrap_or(target_tag);
    if target_ver == current_version.strip_prefix('v').unwrap_or(current_version) {
        return Err("Selected rollback version is already installed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_beta_opt_in_and_draft_rejection() {
        assert!(is_channel_allowed(false, false, UpdateChannel::Stable, false));
        assert!(!is_channel_allowed(true, false, UpdateChannel::Stable, false));
        assert!(!is_channel_allowed(true, false, UpdateChannel::Beta, false));
        assert!(is_channel_allowed(true, false, UpdateChannel::Beta, true));
        assert!(!is_channel_allowed(false, true, UpdateChannel::Beta, true));
    }

    #[test]
    fn validates_tags_and_attestation_urls() {
        assert!(is_valid_channel_tag("v0.1.10", false));
        assert!(!is_valid_channel_tag("v0.1.10-beta.1", false));
        assert!(is_valid_channel_tag("v0.1.10-beta.1", true));
        assert!(is_valid_channel_tag("v0.1.10-rc.2", true));
        assert!(!is_valid_channel_tag("v0.1.10-nightly.1", true));
        assert!(!is_valid_channel_tag("v0.1.10/../evil", true));

        assert!(is_valid_attestation_url("https://github.com/Jin990/EXJIN/attestations/12345"));
        assert!(!is_valid_attestation_url("https://github.com/ss-kit/EXJIN-Test/attestations/12345"));
        assert!(!is_valid_attestation_url("https://github.com/Jin990/EXJIN/attestations/../evil"));
        assert!(!is_valid_attestation_url("https://github.com/Jin990/EXJIN/attestations/12?x=1"));
    }

    #[test]
    fn strict_sha256_manifest_rejects_duplicates_and_verifies_bytes() {
        let digest = format!("{:x}", Sha256::digest(b"exjin"));
        let manifest = format!("{digest}  exjin-win64.zip\n");
        assert_eq!(parse_strict_sha256(&manifest, "exjin-win64.zip").as_deref(), Some(digest.as_str()));
        assert!(verify_bytes_sha256(b"exjin", &digest));
        assert!(!verify_bytes_sha256(b"tampered", &digest));

        let dup = format!("{manifest}{manifest}");
        assert!(parse_strict_sha256(&dup, "exjin-win64.zip").is_none());
        assert!(parse_strict_sha256("not-a-hash  exjin-win64.zip", "exjin-win64.zip").is_none());
    }

    #[test]
    fn rollback_requires_consent_and_different_stable_version() {
        assert!(validate_rollback_request("0.1.10", "v0.1.9", false).is_err());
        assert!(validate_rollback_request("0.1.10", "v0.1.10", true).is_err());
        assert!(validate_rollback_request("0.1.10", "v0.1.9-beta.1", true).is_err());
        assert!(validate_rollback_request("0.1.10", "v0.1.9", true).is_ok());
    }
}
