//! Public EXJIN releases use HTTPS without login; private test releases use GitHub CLI.
//! The channel is fixed at build time to one of the two EXJIN repositories.
//! The launcher does not receive or store a GitHub token.
use super::*;
use std::process::{Command, Stdio};

const HOST: &str = "api.github.com";
// Earlier releases have differently named executable pairs; install those manually.
const MIN_VERSION: &str = "0.1.5";

#[derive(Clone, Copy)]
struct Channel {
    repo: &'static str,
    page: &'static str,
    asset_prefix: &'static str,
}

const PRODUCTION: Channel = Channel {
    repo: "repos/Jin990/EXJIN",
    page: "https://github.com/Jin990/EXJIN/releases",
    asset_prefix: "https://api.github.com/repos/Jin990/EXJIN/releases/assets/",
};
const TEST: Channel = Channel {
    repo: "repos/ss-kit/EXJIN-Test",
    page: "https://github.com/ss-kit/EXJIN-Test/releases",
    asset_prefix: "https://api.github.com/repos/ss-kit/EXJIN-Test/releases/assets/",
};

fn selected_channel() -> Channel {
    // The build script rejects every other value; there is no runtime override.
    match env!("EXJIN_UPDATE_REPOSITORY") {
        "Jin990/EXJIN" => PRODUCTION,
        "ss-kit/EXJIN-Test" => TEST,
        _ => unreachable!("Invalid EXJIN update channel"),
    }
}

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

fn cli() -> Result<Command> {
    // Use the official GitHub CLI installer locations, not an executable in
    // the game's working directory or a relative path supplied by a release.
    let gh = ["ProgramW6432", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|base| {
            let root = PathBuf::from(base);
            [root.join("GitHub CLI").join("gh.exe"),
             root.join("Programs").join("GitHub CLI").join("gh.exe")]
        })
        .find(|path| path.is_absolute() && path.is_file())
        .context("GitHub CLI is required for private EXJIN updates. Install GitHub CLI and run gh auth login.")?;
    let mut command = Command::new(gh);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command.env("GH_PROMPT_DISABLED", "1")
        .env_remove("GH_DEBUG")
        .stdin(Stdio::null())
        .args(["api", "--hostname", "github.com", "--method", "GET"]);
    Ok(command)
}

fn known_version(tag: &str) -> Option<SemVer> {
    let version = history::stable(tag)?;
    (version >= parse_semver(MIN_VERSION)?).then_some(version)
}

fn info(channel: Channel, release: Release) -> Result<UpdateInfo> {
    let tag = &release.tag_name;
    ensure!(!release.prerelease && !release.draft && known_version(tag).is_some(),
        "Not a versioned EXJIN release");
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
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name,
        release_url: format!("{}/tag/{tag}", channel.page),
        notes: release.body.unwrap_or_default(),
        asset_url: Some(format!("{}{}", channel.asset_prefix, zip.id)),
        asset_size: Some(zip.size),
        checksums_url: Some(format!("{}{}", channel.asset_prefix, sums.id)),
        source: HOST.to_owned(),
    })
}

fn public_client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .referer(false)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(300))
        .user_agent(format!("EXJIN/{CURRENT_VERSION}"))
        .redirect(Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() <= 3
                && url.scheme() == "https"
                && url.username().is_empty() && url.password().is_none()
                && url.port().is_none()
                && matches!(url.host_str(), Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com"))
            {
                attempt.follow()
            } else {
                attempt.error("Unexpected GitHub asset redirect")
            }
        }))
        .build().context("Creating EXJIN public updater")
}

fn public_url(channel: Channel, version: &str, name: &str) -> Result<String> {
    let tag = format!("v{version}");
    ensure!(known_version(&tag).is_some(), "Invalid EXJIN release version");
    ensure!(matches!(name, ASSET_NAME | CHECKSUMS_NAME), "Invalid EXJIN asset name");
    Ok(format!("{}/download/{tag}/{name}", channel.page))
}

fn public_releases(channel: Channel) -> Result<Vec<UpdateInfo>> {
    let response = public_client()?
        .get(format!("https://{HOST}/{}/releases?per_page=100", channel.repo))
        .header("Accept", "application/vnd.github+json").send()?
        .error_for_status()?;
    let mut bytes = Vec::new();
    response.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8 * 1024 * 1024, "Release metadata exceeds size limit");
    let releases: Vec<Release> = serde_json::from_slice(&bytes).context("Reading public releases")?;
    collect_releases(channel, releases, true)
}

fn collect_releases(channel: Channel, releases: Vec<Release>, public: bool) -> Result<Vec<UpdateInfo>> {
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        if release.draft || release.prerelease { continue; }
        let Some(version) = known_version(&release.tag_name) else { continue };
        if let Ok(mut entry) = info(channel, release) {
            if public {
                entry.asset_url = Some(public_url(channel, &entry.latest_version, ASSET_NAME)?);
                entry.checksums_url = Some(public_url(channel, &entry.latest_version, CHECKSUMS_NAME)?);
            }
            ensure!(versions.insert(version, entry).is_none(), "Duplicate EXJIN release version");
        }
    }
    Ok(versions.into_values().rev().collect())
}

fn private_releases(channel: Channel) -> Result<Vec<UpdateInfo>> {
    let output = cli()?.arg(format!("{}/releases?per_page=100", channel.repo)).output()
        .context("Starting GitHub CLI")?;
    ensure!(output.status.success(), "Cannot access private EXJIN releases. Run gh auth status and check repository access.");
    ensure!(output.stdout.len() <= 8 * 1024 * 1024, "Release metadata exceeds size limit");
    let releases: Vec<Release> = serde_json::from_slice(&output.stdout).context("Reading GitHub releases")?;
    collect_releases(channel, releases, false)
}

fn read_releases() -> Result<Vec<UpdateInfo>> {
    let channel = selected_channel();
    // A public repository with no published compatible releases is not an
    // authentication error. A private repository requires the user's existing
    // gh login; never borrow credentials or switch update channels.
    match public_releases(channel) {
        Ok(entries) => Ok(entries),
        Err(error) => private_releases(channel).with_context(|| {
            format!("Cannot read {} releases via public HTTPS ({error:#}); private access requires GitHub CLI", channel.repo)
        }),
    }
}

pub(super) fn latest() -> Result<UpdateInfo> {
    read_releases()?.into_iter().next().with_context(|| {
        format!("No published compatible EXJIN release found in {}", selected_channel().repo)
    })
}

pub(super) fn rollback(tag: &str) -> Result<UpdateInfo> {
    let version = known_version(tag).context("Invalid EXJIN release version")?;
    ensure!(version < parse_semver(CURRENT_VERSION).context("Invalid current version")?,
        "Choose an older EXJIN release");
    read_releases()?.into_iter().find(|entry| format!("v{}", entry.latest_version) == tag)
        .context("The requested EXJIN release is unavailable")
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    Ok(read_releases()?.into_iter()
        .filter(|item| is_newer(&item.latest_version, CURRENT_VERSION))
        .collect())
}

fn asset_id(channel: Channel, url: &str) -> Result<u64> {
    let tail = url.strip_prefix(channel.asset_prefix).context("Asset is outside the selected EXJIN update channel")?;
    ensure!(!tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()), "Invalid asset ID");
    let id: u64 = tail.parse()?;
    ensure!(id > 0, "Invalid asset ID");
    Ok(id)
}

fn download_asset(channel: Channel, url: &str, version: &str, name: &str, dir: &Path, max: u64) -> Result<NamedTempFile> {
    if url == public_url(channel, version, name)? {
        let response = public_client()?.get(url).send()?.error_for_status()?;
        if let Some(size) = response.content_length() {
            ensure!((1..=max).contains(&size), "Invalid public asset size");
        }
        let mut temp = NamedTempFile::new_in(dir).or_else(|_| NamedTempFile::new())?;
        let size = std::io::copy(&mut response.take(max + 1), temp.as_file_mut())?;
        ensure!((1..=max).contains(&size), "Invalid downloaded asset size");
        return Ok(temp);
    }
    let id = asset_id(channel, url)?;
    let temp = NamedTempFile::new_in(dir).or_else(|_| NamedTempFile::new())?;
    let output = cli()?
        .arg(format!("{}/releases/assets/{id}", channel.repo))
        .args(["--header", "Accept: application/octet-stream"])
        .stdout(Stdio::from(temp.as_file().try_clone()?))
        .output().context("Downloading private EXJIN release asset")?;
    ensure!(output.status.success(), "GitHub CLI could not download the private release asset");
    let size = temp.as_file().metadata()?.len();
    ensure!((1..=max).contains(&size), "Invalid downloaded asset size");
    Ok(temp)
}

pub(super) fn download(app: &AppHandle, info: &UpdateInfo, dir: &Path) -> Result<NamedTempFile> {
    let sums_url = info.checksums_url.as_deref().context("Missing checksum asset")?;
    let zip_url = info.asset_url.as_deref().context("Missing archive asset")?;
    emit_progress(app, "checking", "Fetching EXJIN checksums…", 0, info.asset_size);
    let channel = selected_channel();
    let sums = download_asset(channel, sums_url, &info.latest_version, CHECKSUMS_NAME, dir, 64 * 1024)?;
    let expected = parse_checksum(&fs::read_to_string(sums.path())?, ASSET_NAME)
        .context("Release does not contain a valid archive checksum")?;
    emit_progress(app, "downloading", "Downloading EXJIN update…", 0, info.asset_size);
    let mut zip = download_asset(channel, zip_url, &info.latest_version, ASSET_NAME, dir, MAX_RELEASE_ZIP)?;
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
    fn only_private_repo_asset_ids() {
        assert_eq!(asset_id(PRODUCTION, &format!("{}123", PRODUCTION.asset_prefix)).unwrap(), 123);
        assert_eq!(asset_id(TEST, &format!("{}123", TEST.asset_prefix)).unwrap(), 123);
        assert!(asset_id(PRODUCTION, &format!("{}123", TEST.asset_prefix)).is_err());
        assert!(asset_id(TEST, &format!("{}123", PRODUCTION.asset_prefix)).is_err());
        for url in ["https://evil.example/123", "https://api.github.com/repos/other/repo/releases/assets/123",
                    "https://api.github.com/repos/Jin990/EXJIN/releases/assets/1?x=2",
                    "https://api.github.com/repos/Jin990/EXJIN/releases/assets/0"] {
            assert!(asset_id(PRODUCTION, url).is_err());
        }
    }
    #[test]
    fn public_downloads_use_fixed_release_urls() {
        assert_eq!(public_url(PRODUCTION, "0.1.5", ASSET_NAME).unwrap(),
            "https://github.com/Jin990/EXJIN/releases/download/v0.1.5/exjin-win64.zip");
        assert!(public_url(PRODUCTION, "0.1.5/../", ASSET_NAME).is_err());
        assert!(public_url(PRODUCTION, "0.1.5", "other.zip").is_err());
        let draft = r#"{"tag_name":"v0.1.5","draft":true,"prerelease":false,
            "name":"Test","body":null,"assets":[
            {"id":123,"name":"exjin-win64.zip","size":42},
            {"id":456,"name":"SHA256SUMS.txt","size":90}]}"#;
        assert!(collect_releases(PRODUCTION, vec![serde_json::from_str(draft).unwrap()], true).unwrap().is_empty());
        assert!(collect_releases(TEST, vec![serde_json::from_str(draft).unwrap()], false).unwrap().is_empty());
        let public = draft.replace("\"draft\":true", "\"draft\":false");
        let entries = collect_releases(PRODUCTION, vec![serde_json::from_str(&public).unwrap()], true).unwrap();
        assert_eq!(entries[0].asset_url.as_deref(), Some("https://github.com/Jin990/EXJIN/releases/download/v0.1.5/exjin-win64.zip"));
    }

    #[test]
    fn metadata_requires_exact_assets() {
        let fixture = r#"{"tag_name":"v99.1.3","draft":false,"prerelease":false,
            "name":"Test","body":null,"assets":[
              {"id":123,"name":"exjin-win64.zip","size":42},
              {"id":456,"name":"SHA256SUMS.txt","size":90}]}"#;
        let valid = info(PRODUCTION, serde_json::from_str(fixture).unwrap()).unwrap();
        let test = info(TEST, serde_json::from_str(fixture).unwrap()).unwrap();
        assert_eq!(test.asset_url.as_deref(), Some("https://api.github.com/repos/ss-kit/EXJIN-Test/releases/assets/123"));
        assert!(valid.update_available);
        assert_eq!(valid.asset_url.as_deref(), Some("https://api.github.com/repos/Jin990/EXJIN/releases/assets/123"));
        assert!(info(PRODUCTION, serde_json::from_str(&fixture.replace("SHA256SUMS.txt", "other.txt")).unwrap()).is_err());
        assert!(info(PRODUCTION, serde_json::from_str(&fixture.replace("\"id\":456", "\"id\":123")).unwrap()).is_err());
    }
}
