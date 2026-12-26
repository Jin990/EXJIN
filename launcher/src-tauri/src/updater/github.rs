//! Private fork updates through the user's existing GitHub CLI login.
//! Only release metadata and asset IDs from the fixed ExVodka repository are used.
//! The launcher does not receive or store a GitHub token.
use super::*;
use std::process::{Command, Stdio};

const REPO: &str = "repos/Jin990/ExVodka";
const HOST: &str = "api.github.com";
const PAGE: &str = "https://github.com/Jin990/ExVodka/releases";
const MIN_VERSION: &str = "0.1.2";
const ASSET_PREFIX: &str = "https://api.github.com/repos/Jin990/ExVodka/releases/assets/";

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
        .context("GitHub CLI is required for private ExVodka updates. Install GitHub CLI and run gh auth login.")?;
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

fn info(release: Release) -> Result<UpdateInfo> {
    let tag = &release.tag_name;
    ensure!(!release.prerelease && known_version(tag).is_some(),
        "Not a versioned ExVodka release");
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
    let release_name = if release.draft { format!("{name} (private test draft)") } else { name.to_owned() };
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        update_available: is_newer(CURRENT_VERSION, &latest_version),
        latest_version,
        release_name,
        release_url: format!("{PAGE}/tag/{tag}"),
        notes: release.body.unwrap_or_default(),
        asset_url: Some(format!("{ASSET_PREFIX}{}", zip.id)),
        asset_size: Some(zip.size),
        checksums_url: Some(format!("{ASSET_PREFIX}{}", sums.id)),
        source: HOST.to_owned(),
    })
}

fn read_releases() -> Result<Vec<UpdateInfo>> {
    let output = cli()?.arg(format!("{REPO}/releases?per_page=100")).output()
        .context("Starting GitHub CLI")?;
    ensure!(output.status.success(), "Cannot access private ExVodka releases. Run gh auth status and check repository access.");
    ensure!(output.stdout.len() <= 8 * 1024 * 1024, "Release metadata exceeds size limit");
    let releases: Vec<Release> = serde_json::from_slice(&output.stdout).context("Reading GitHub releases")?;
    let mut versions = std::collections::BTreeMap::new();
    for release in releases {
        let Some(version) = known_version(&release.tag_name) else { continue };
        if let Ok(entry) = info(release) {
            ensure!(versions.insert(version, entry).is_none(), "Duplicate ExVodka release version");
        }
    }
    Ok(versions.into_values().rev().collect())
}

pub(super) fn latest() -> Result<UpdateInfo> {
    read_releases()?.into_iter().next().context("No complete versioned ExVodka release found")
}

pub(super) fn rollback(tag: &str) -> Result<UpdateInfo> {
    let version = known_version(tag).context("Invalid ExVodka release version")?;
    ensure!(version < parse_semver(CURRENT_VERSION).context("Invalid current version")?,
        "Choose an older ExVodka release");
    read_releases()?.into_iter().find(|entry| format!("v{}", entry.latest_version) == tag)
        .context("The requested private ExVodka release is unavailable")
}

pub fn previous_releases() -> Result<Vec<UpdateInfo>> {
    Ok(read_releases()?.into_iter()
        .filter(|item| is_newer(&item.latest_version, CURRENT_VERSION))
        .collect())
}

fn asset_id(url: &str) -> Result<u64> {
    let tail = url.strip_prefix(ASSET_PREFIX).context("Asset is outside the ExVodka repository")?;
    ensure!(!tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()), "Invalid asset ID");
    let id: u64 = tail.parse()?;
    ensure!(id > 0, "Invalid asset ID");
    Ok(id)
}

fn download_asset(url: &str, dir: &Path, max: u64) -> Result<NamedTempFile> {
    let id = asset_id(url)?;
    let temp = NamedTempFile::new_in(dir).or_else(|_| NamedTempFile::new())?;
    let output = cli()?
        .arg(format!("{REPO}/releases/assets/{id}"))
        .args(["--header", "Accept: application/octet-stream"])
        .stdout(Stdio::from(temp.as_file().try_clone()?))
        .output().context("Downloading private ExVodka release asset")?;
    ensure!(output.status.success(), "GitHub CLI could not download the private release asset");
    let size = temp.as_file().metadata()?.len();
    ensure!((1..=max).contains(&size), "Invalid downloaded asset size");
    Ok(temp)
}

pub(super) fn download(app: &AppHandle, info: &UpdateInfo, dir: &Path) -> Result<NamedTempFile> {
    let sums_url = info.checksums_url.as_deref().context("Missing checksum asset")?;
    let zip_url = info.asset_url.as_deref().context("Missing archive asset")?;
    emit_progress(app, "checking", "Fetching ExVodka checksums…", 0, info.asset_size);
    let sums = download_asset(sums_url, dir, 64 * 1024)?;
    let expected = parse_checksum(&fs::read_to_string(sums.path())?, ASSET_NAME)
        .context("Release does not contain a valid archive checksum")?;
    emit_progress(app, "downloading", "Downloading ExVodka update…", 0, info.asset_size);
    let mut zip = download_asset(zip_url, dir, MAX_RELEASE_ZIP)?;
    let size = zip.as_file().metadata()?.len();
    ensure!(Some(size) == info.asset_size, "Release download size differs from metadata");
    zip.as_file_mut().seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    std::io::copy(zip.as_file_mut(), &mut hasher)?;
    zip.as_file_mut().seek(SeekFrom::Start(0))?;
    emit_progress(app, "verifying", "Verifying ExVodka SHA-256…", size, Some(size));
    verify_checksum(hasher, &expected)?;
    Ok(zip)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_versioned_exvodka_builds() {
        assert!(known_version("v0.1.2").is_some());
        assert!(known_version("v0.1.1").is_none());
        assert!(known_version("exvodka-v0.1.1-build-5").is_none());
        assert!(known_version("v0.1.2-beta").is_none());
        assert!(known_version("v0.1.2/../").is_none());
    }
    #[test]
    fn only_private_repo_asset_ids() {
        assert_eq!(asset_id(&format!("{ASSET_PREFIX}123")).unwrap(), 123);
        for url in ["https://evil.example/123", "https://api.github.com/repos/other/repo/releases/assets/123",
                    "https://api.github.com/repos/Jin990/ExVodka/releases/assets/1?x=2",
                    "https://api.github.com/repos/Jin990/ExVodka/releases/assets/0"] {
            assert!(asset_id(url).is_err());
        }
    }
    #[test]
    fn metadata_requires_exact_assets() {
        let fixture = r#"{"tag_name":"v0.1.3","draft":true,"prerelease":false,
            "name":"Test","body":null,"assets":[
              {"id":123,"name":"exvodka-win64.zip","size":42},
              {"id":456,"name":"SHA256SUMS.txt","size":90}]}"#;
        let valid = info(serde_json::from_str(fixture).unwrap()).unwrap();
        assert!(valid.update_available);
        assert_eq!(valid.asset_url.as_deref(), Some("https://api.github.com/repos/Jin990/ExVodka/releases/assets/123"));
        assert!(info(serde_json::from_str(&fixture.replace("SHA256SUMS.txt", "other.txt")).unwrap()).is_err());
        assert!(info(serde_json::from_str(&fixture.replace("\"id\":456", "\"id\":123")).unwrap()).is_err());
    }
}
