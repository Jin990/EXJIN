import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
const file = p => readFileSync(new URL('../../' + p, import.meta.url), 'utf8')
test('EXJIN display identity isolates legacy installs', () => {
  const c = JSON.parse(file('launcher/src-tauri/tauri.conf.json'))
  assert.equal(c.productName, 'EXJIN')
  assert.equal(c.app.windows[0].title, 'EXJIN')
  assert.equal(c.identifier, 'app.jin990.exjin')
  assert.match(c.version, /^\d+\.\d+\.\d+$/)
  const version = c.version.replaceAll('.', '\\.')
  const cargoVersion = new RegExp(`^version = "${version}"$`, 'm')
  assert.equal(JSON.parse(file('launcher/package.json')).version, c.version)
  assert.match(file('apps/larp/Cargo.toml'), cargoVersion)
  assert.match(file('Cargo.lock'), new RegExp(`name = "larp"\nversion = "${version}"`))
  assert.match(file('launcher/src-tauri/Cargo.toml'), cargoVersion)
  assert.match(file('launcher/src-tauri/Cargo.lock'), new RegExp(`name = "larp-launcher"\nversion = "${version}"`))
  assert.match(file('launcher/index.html'), /<title>EXJIN<\/title>/)
  assert.match(file('launcher/src/main.ts'), /import '\.\/exjin\.css'/)
  assert.match(file('crates/larp-overlay/src/perf/draw.rs'), /"EXJIN"/)
  assert.match(file('crates/larp-overlay/src/settings/draw.rs'), /"EXJIN \{\}"/)
})
test('benchmark has no shipped page, tab or advertised capability', () => {
  const shell = file('launcher/src/shell.ts')
  assert.doesNotMatch(shell, /import .*benchmarkPage|page: benchmarkPage/)
  assert.match(shell, /System: \['Health', 'Runtimes', 'Logs'\]/)
  assert.match(shell, /case 'Benchmark': return 'System'/)
  assert.doesNotMatch(file('launcher/src-tauri/src/platform/mod.rs'), /actions: vec!\[[^\]]*"benchmark"/)
  assert.doesNotMatch(file('launcher/src/types.ts').split('export type Tab =')[1].split('\n')[0], /Benchmark/)
})

test('installer never upgrades ExVodka in place', () => {
  const installer = file('scripts/exjin-setup.nsi')
  assert.doesNotMatch(installer, /LEGACY_NAME/)
  assert.doesNotMatch(installer, /Function \.onInit/)
  assert.match(installer, /GetFileAttributesW\(w "\$INSTDIR"\)/)
  assert.match(installer, /IntOp \$2 \$2 & 0x400/)
  assert.match(installer, /ReadRegStr \$3 HKCU "Software\\ExVodka" "InstallDir"/)
  assert.match(installer, /ReadRegStr \$3 HKCU "Software\\VODKA" "InstallDir"/)
  assert.match(installer, /exvodka\.exe" blocked/)
  assert.match(installer, /vodka\.exe" blocked/)
  assert.match(installer, /SetErrorLevel 1\s+Abort/)
  assert.match(file('launcher/src-tauri/src/config.rs'), /exjin-config\.json/)
})

test('new build, packaging and launcher agree on executable names', () => {
  assert.match(file('apps/larp/Cargo.toml'), /name = "exjin"/)
  assert.match(file('scripts/build-release.ps1'), /'exjin-launcher\.exe'/)
  assert.match(file('scripts/build-release.ps1'), /'EXJIN-Setup\.exe'/)
  assert.match(file('launcher/src-tauri/src/updater.rs'), /ASSET_NAME: &str = "exjin-win64\.zip"/)
  assert.match(file('launcher/src-tauri/src/config.rs'), /eq_ignore_ascii_case\("exvodka\.exe"\)/)
  assert.match(file('launcher/src-tauri/src/config.rs'), /parent\.join\("exjin\.exe"\)/)
})

test('native configuration fixtures use the same filename as production', () => {
  const root = 'launcher/src-tauri/src/'
  assert.match(file(root + 'config.rs'), /const CONFIG_FILE: &str = "exjin-config\.json"/)
  assert.match(file(root + 'config.rs'), /write_config\(&base\.join\(CONFIG_FILE\)/)
  for (const name of ['profiles.rs', 'mods.rs', 'mods/profiles.rs', 'quick_play.rs',
    'playtime.rs', 'process/tests_launch.rs', 'process/tests_linux.rs', 'save_import/tests/page.rs']) {
    const source = file(root + name)
    assert.match(source, /crate::config::CONFIG_FILE/)
    assert.doesNotMatch(source, /\.join\("exvodka-config\.json"\)/)
  }
  assert.match(file(root + 'profiles.rs'), /\[crate::config::CONFIG_FILE, "exvodka-config\.json", "launcher-config\.json"\]/)
  const linux = file(root + 'platform/linux/legacy_config.rs')
  assert.match(linux, /vodka\/exvodka-config\.json/)
  assert.match(linux, /vodka\/launcher-config\.json/)
  assert.match(file(root + 'platform/linux/paths.rs'), /join\("vodka\/data"\)/)
})

test('expensive Windows validation waits on both Linux gates', () => {
  const workflow = file('.github/workflows/exjin-build.yml')
  assert.match(workflow, /windows-exjin:\s*\n\s*if: [^\n]+\n\s*needs: \[policy, native-launcher, linux-portable\]/)
  assert.match(workflow, /\$ErrorActionPreference = 'Continue'\s*\n\s*\$env:LARP_RRRAW_ADAPTER = 'warp'/)
})
