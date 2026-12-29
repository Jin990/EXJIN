//! EXJIN releases always use the official public repository over HTTPS.
//! Test builds use the same release source; no credentials or GitHub CLI are required.
use super::*;

const HOST: &str = "api.github.com";
// Earlier releases have differently named executable pairs; install those manually.
const MIN_VERSION: &str = "0.1.5";

const OFFICIAL_REPO: &str = "repos/Jin990/EXJIN";
const RELEASE_PAGE: &str = "https://github.com/Jin990/EXJIN/releases";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    name: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
}

fn known_version(tag: &str) -> Option<SemVer> {
    let version = history::stable(tag)?;
    (version >= parse_semver(MIN_VERSION)?).then_some(version)
}

fn info(release: Release) -> Result<UpdateInfo> {
    let tag = &release.tag_name;
    ensure!(
        crate::exjin::update_policy::is_channel_allowed(
            release.prerelease,
            release.draft,
            crate::exjin::update_policy::UpdateChannel::Stable,
            false,
        ) && known_version(tag).is_some(),
        "Not a versioned EXJIN release"
    );
    let asset = |name: &str, max: u64| -> Result<&Asset> {
        let mut matches = release.assets.iter().filter(|asset| asset.name.eq_ignore_ascii_case(name));
        let file = matches.next().with_context(|| format!("Missing {name}"))?;
        ensure!(matches.next().is_none() && file.name == name && file.id > 0
            && (1..=max).contains(&file.size), "Invalid {name}");
        Ok(file)
    };
    let zip = asset(ASSET_NAME, MAX_RELEASE_ZIP)?;
    let sums = asset(CHECKSUMS_NAME, 64 * 1024)?;
    ensure!(zip.id != sums.id, "Ambiguous release asset IDs");
    let latest_version = tag[1..].to_owned();
    let name = release.name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(tag);
    let release_name = name.to_owned();
    let asset_url = public_url(&latest_version, ASSET_NAME)?;
    let checksums_url = public_url(&latest_version, CHECKSUMS_NAME)?;
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name,
        release_url: format!("{RELEASE_PAGE}/tag/{tag}"),
        notes: release.body.unwrap_or_default(),
        asset_url: Some(asset_url),
        asset_size: Some(zip.size),
        checksums_url: Some(checksums_url),
        source: HOST.to_owned(),
    })
}

// Only asset responses may redirect, and only to GitHub's release CDNs.
fn allowed_asset_redirect(url: &Url, previous: usize) -> bool {
    previous <= 3
        && previous <= crate::exjin::update_policy::MAX_REDIRECT_HOPS
        && url.scheme() == "https"
        && url.username().is_empty() && url.password().is_none()
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|h| crate::exjin::update_policy::ALLOWED_CDN_HOSTS.contains(&h))
}

fn public_client(allow_asset_redirects: bool) -> Result<Client> {
    Client::builder()
        .https_only(true)
        .referer(false)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .user_agent(format!("EXJIN/{CURRENT_VERSION}"))
        .redirect(Policy::custom(move |attempt| {
            if allow_asset_redirects && allowed_asset_redirect(attempt.url(), attempt.previous().len()) {
                attempt.follow()
            } else {
                attempt.error("Unexpected GitHub asset redirect")
            }
        }))
        .build().context("Creating EXJIN public updater")
}

fn public_url(version: &str, name: &str) -> Result<String> {
    let tag = format!("v{version}");
    ensure!(known_version(&tag).is_some(), "Invalid EXJIN release version");
    ensure!(matches!(name, ASSET_NAME | CHECKSUMS_NAME), "Invalid EXJIN asset name");
    Ok(format!("{RELEASE_PAGE}/download/{tag}/{name}"))
}

fn public_releases() -> Result<Vec<UpdateInfo>> {
    // Release metadata must come directly from the official API, never a CDN.
    let response = public_client(false)?
        .get(format!("https://{HOST}/{OFFICIAL_REPO}/releases?per_page=100"))
        .header("Accept", "application/vnd.github+json").send()?
        .error_for_status()?;
    let mut bytes = Vec::new();
    response.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8 * 1024 * 1024, "Release metadata exceeds size limit");
    let releases: Vec<Release> = serde_json::from_slice(&bytes).context("Reading public releases")?;
    collect_releases(releases)
}

fn collect_releases(releases: Vec<Release>) -> Result<Vec<UpdateInfo>> {
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        if release.draft || release.prerelease { continue; }
        let Some(version) = known_version(&release.tag_name) else { continue };
        if let Ok(entry) = info(release) {
            ensure!(versions.insert(version, entry).is_none(), "Duplicate EXJIN release version");
        }
    }
    Ok(versions.into_values().rev().collect())
}

pub(super) fn latest() -> Result<UpdateInfo> {
    public_releases()?.into_iter().next().with_context(|| {
        format!("No published compatible EXJIN release found in {OFFICIAL_REPO}")
    })
}

pub(super) fn rollback(tag: &str) -> Result<UpdateInfo> {
    let version = known_version(tag).context("Invalid EXJIN release version")?;
    ensure!(version < parse_semver(CURRENT_VERSION).context("Invalid current version")?,
        "Choose an older EXJIN release");
    public_releases()?.into_iter().find(|entry| format!("v{}", entry.latest_version) == tag)
        .context("The requested EXJIN release is unavailable")
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    Ok(public_releases()?.into_iter()
        .filter(|item| is_newer(&item.latest_version, CURRENT_VERSION))
        .collect())
}

fn approved_asset_url(url: &str, version: &str, name: &str) -> Result<()> {
    ensure!(url == public_url(version, name)?,
        "Asset is outside the official EXJIN release or does not match the approved version");
    Ok(())
}

fn download_asset(url: &str, version: &str, name: &str, dir: &Path, max: u64) -> Result<NamedTempFile> {
    // Validate the exact official URL before creating a client or touching disk.
    approved_asset_url(url, version, name)?;
    let response = public_client(true)?.get(url).send()?.error_for_status()?;
    if let Some(size) = response.content_length() {
        ensure!((1..=max).contains(&size), "Invalid public asset size");
    }
    let mut temp = NamedTempFile::new_in(dir).or_else(|_| NamedTempFile::new())?;
    let size = std::io::copy(&mut response.take(max + 1), temp.as_file_mut())?;
    ensure!((1..=max).contains(&size), "Invalid downloaded asset size");
    Ok(temp)
}

pub(super) fn download(app: &AppHandle, info: &UpdateInfo, dir: &Path) -> Result<NamedTempFile> {
    let sums_url = info.checksums_url.as_deref().context("Missing checksum asset")?;
    let zip_url = info.asset_url.as_deref().context("Missing archive asset")?;
    emit_progress(app, "checking", "Fetching EXJIN checksums…", 0, info.asset_size);
    let sums = download_asset(sums_url, &info.latest_version, CHECKSUMS_NAME, dir, 64 * 1024)?;
    let expected = parse_checksum(&fs::read_to_string(sums.path())?, ASSET_NAME)
        .context("Release does not contain a valid archive checksum")?;
    let strict = crate::exjin::update_policy::parse_strict_sha256(
        &fs::read_to_string(sums.path())?,
        ASSET_NAME,
    )
    .context("Release checksum manifest contains duplicate or invalid entries")?;
    ensure!(expected == strict, "Checksum manifest validation mismatch");
    emit_progress(app, "downloading", "Downloading EXJIN update…", 0, info.asset_size);
    let mut zip = download_asset(zip_url, &info.latest_version, ASSET_NAME, dir, MAX_RELEASE_ZIP)?;
    let size = zip.as_file().metadata()?.len();
    ensure!(Some(size) == info.asset_size, "Release download size differs from metadata");
    zip.as_file_mut().seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    std::io::copy(zip.as_file_mut(), &mut hasher)?;
    zip.as_file_mut().seek(SeekFrom::Start(0))?;
    emit_progress(app, "verifying", "Verifying EXJIN SHA-256…", size, Some(size));
    verify_checksum(hasher, &expected)?;
    Ok(zip)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_versioned_exjin_builds() {
        assert!(known_version("v0.1.5").is_some());
        assert!(known_version("v0.1.4").is_none());
        assert!(known_version("v0.1.1").is_none());
        assert!(known_version("exvodka-v0.1.1-build-5").is_none());
        assert!(known_version("v0.1.2-beta").is_none());
        assert!(known_version("v0.1.2/../").is_none());
    }
    #[test]
    fn redirects_require_github_release_cdn_https_and_a_bounded_chain() {
        for host in ["release-assets.githubusercontent.com", "objects.githubusercontent.com"] {
            let url = Url::parse(&format!("https://{host}/asset?signature=test")).unwrap();
            assert!(allowed_asset_redirect(&url, 1));
            assert!(!allowed_asset_redirect(&url, 4));
        }
        for raw in [
            "http://release-assets.githubusercontent.com/asset",
            "https://release-assets.githubusercontent.com.evil.example/asset",
            "https://release-assets.githubusercontent.com@evil.example/asset",
            "https://user:pass@release-assets.githubusercontent.com/asset",
            "https://release-assets.githubusercontent.com:8443/asset",
            "https://github.com/Jin990/EXJIN/releases",
            "https://api.github.com/repos/Jin990/EXJIN/releases",
        ] {
            assert!(!allowed_asset_redirect(&Url::parse(raw).unwrap(), 1), "{raw}");
        }
    }
    #[test]
    fn approved_assets_only_use_official_release_and_version() {
        assert_eq!(OFFICIAL_REPO, "repos/Jin990/EXJIN");
        let version = "0.1.8";
        let official = public_url(version, ASSET_NAME).unwrap();
        assert!(approved_asset_url(&official, version, ASSET_NAME).is_ok());
        let sums = public_url(version, CHECKSUMS_NAME).unwrap();
        assert!(approved_asset_url(&sums, version, CHECKSUMS_NAME).is_ok());
        for url in [
            "https://github.com/ss-kit/EXJIN-Test/releases/download/v0.1.8/exjin-win64.zip",
            "https://api.github.com/repos/Jin990/EXJIN/releases/assets/123",
            "https://github.com/Jin990/EXJIN/releases/download/v0.1.7/exjin-win64.zip",
            "https://github.com/Jin990/EXJIN/releases/download/v0.1.8/SHA256SUMS.txt",
            "https://github.com/Jin990/EXJIN/releases/download/v0.1.8/exjin-win64.zip?x=1",
            "https://evil.example/exjin-win64.zip",
        ] {
            assert!(approved_asset_url(url, version, ASSET_NAME).is_err(), "{url}");
        }
    }
    #[test]
    fn public_downloads_use_fixed_release_urls() {
        assert_eq!(public_url("0.1.5", ASSET_NAME).unwrap(),
            "https://github.com/Jin990/EXJIN/releases/download/v0.1.5/exjin-win64.zip");
        assert!(public_url("0.1.5/../", ASSET_NAME).is_err());
        assert!(public_url("0.1.5", "other.zip").is_err());
        let draft = r#"{"tag_name":"v0.1.5","draft":true,"prerelease":false,
            "name":"Test","body":null,"assets":[
            {"id":123,"name":"exjin-win64.zip","size":42},
            {"id":456,"name":"SHA256SUMS.txt","size":90}]}"#;
        assert!(collect_releases(vec![serde_json::from_str(draft).unwrap()]).unwrap().is_empty());
        let prerelease = draft.replace("\"draft\":true", "\"draft\":false").replace("\"prerelease\":false", "\"prerelease\":true");
        assert!(collect_releases(vec![serde_json::from_str(&prerelease).unwrap()]).unwrap().is_empty());
        let public = draft.replace("\"draft\":true", "\"draft\":false");
        let entries = collect_releases(vec![serde_json::from_str(&public).unwrap()]).unwrap();
        assert_eq!(entries[0].asset_url.as_deref(), Some("https://github.com/Jin990/EXJIN/releases/download/v0.1.5/exjin-win64.zip"));
    }

    #[test]
    fn metadata_requires_exact_assets() {
        let fixture = r#"{"tag_name":"v99.1.3","draft":false,"prerelease":false,
            "name":"Test","body":null,"assets":[
              {"id":123,"name":"exjin-win64.zip","size":42},
              {"id":456,"name":"SHA256SUMS.txt","size":90}]}"#;
        let valid = info(serde_json::from_str(fixture).unwrap()).unwrap();
        assert!(valid.update_available);
        assert_eq!(valid.asset_url.as_deref(), Some("https://github.com/Jin990/EXJIN/releases/download/v99.1.3/exjin-win64.zip"));
        assert_eq!(valid.checksums_url.as_deref(), Some("https://github.com/Jin990/EXJIN/releases/download/v99.1.3/SHA256SUMS.txt"));
        assert_eq!(valid.release_url, "https://github.com/Jin990/EXJIN/releases/tag/v99.1.3");
        assert!(info(serde_json::from_str(&fixture.replace("SHA256SUMS.txt", "other.txt")).unwrap()).is_err());
        assert!(info(serde_json::from_str(&fixture.replace("\"id\":456", "\"id\":123")).unwrap()).is_err());
        assert!(info(serde_json::from_str(&fixture.replace("\"size\":42", "\"size\":0")).unwrap()).is_err());
        assert!(info(serde_json::from_str(&fixture.replace("\"size\":90", "\"size\":65537")).unwrap()).is_err());
        assert!(info(serde_json::from_str(&fixture.replace("exjin-win64.zip", "EXJIN-WIN64.ZIP")).unwrap()).is_err());
        let duplicates = vec![serde_json::from_str(fixture).unwrap(), serde_json::from_str(fixture).unwrap()];
        assert!(collect_releases(duplicates).is_err());
    }
}
