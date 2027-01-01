import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'

const read = path => readFileSync(new URL('../src-tauri/' + path, import.meta.url), 'utf8')
const source = read('src/updater/github.rs').split('#[cfg(test)]')[0]
const build = read('build.rs')
const workflow = readFileSync(new URL('../../.github/workflows/exjin-build.yml', import.meta.url), 'utf8')

test('Windows builds have one fixed official release repository and no CI/runtime override', () => {
  assert.match(source, /const OFFICIAL_REPO: &str = "repos\/Jin990\/EXJIN";/)
  assert.match(source, /const RELEASE_PAGE: &str = "https:\/\/github\.com\/Jin990\/EXJIN\/releases";/)
  assert.match(source, /https:\/\/\{HOST\}\/\{OFFICIAL_REPO\}\/releases\?per_page=100/)
  assert.doesNotMatch(source, /ss-kit\/EXJIN-Test|EXJIN_UPDATE_REPOSITORY|env!\(|std::env::|env::var/)
  assert.doesNotMatch(build, /EXJIN_UPDATE_REPOSITORY/)
  assert.doesNotMatch(workflow, /EXJIN_UPDATE_REPOSITORY/)
})

test('official public updates require no account, token, or GitHub CLI', () => {
  assert.doesNotMatch(source, /Command::new|private_releases|GH_TOKEN|GITHUB_TOKEN|Authorization|bearer_auth/)
  assert.match(source, /\.https_only\(true\)/)
  assert.match(source, /\.referer\(false\)/)
  assert.match(source, /if allow_asset_redirects && allowed_asset_redirect\(attempt\.url\(\), attempt\.previous\(\)\.len\(\)\)/)
  assert.match(source, /fn allowed_asset_redirect\(url: &Url, previous: usize\) -> bool \{\s*previous <= 3/)
  assert.match(source, /public_client\(false\)\?\s*\.get\(format!\("https:\/\/\{HOST\}\/\{OFFICIAL_REPO\}\/releases\?per_page=100"\)\)/)
})

test('the update archive is pinned to the approved release and verified before installation', () => {
  const download = source.slice(source.indexOf('fn download_asset('), source.indexOf('pub(super) fn download('))
  assert.match(download, /approved_asset_url\(url, version, name\)\?;\s*let response = public_client\(true\)\?\.get\(url\)/)
  assert.match(source, /url == public_url\(version, name\)\?/)
  assert.match(source, /parse_checksum\(&fs::read_to_string\(sums\.path\(\)\)\?, ASSET_NAME\)/)
  assert.match(source, /verify_checksum\(hasher, &expected\)\?;/)
})

// A validation run in the private test repository can never publish even if
// it is dispatched on main with draft_release or publish_latest selected.
test('test repository builds cannot create releases', () => {
  assert.match(workflow, /draft-release:\s*if: \$\{\{ github\.repository == 'Jin990\/EXJIN' && github\.ref == 'refs\/heads\/main' && github\.event_name == 'workflow_dispatch' && !inputs\.preflight_only && \(inputs\.draft_release \|\| inputs\.publish_latest\) \}\}/)
  assert.match(workflow, /if \(\$publish\) \{ throw 'Hosted CI does not qualify hardware\./)
  assert.doesNotMatch(workflow, /^  push:/m)
})
