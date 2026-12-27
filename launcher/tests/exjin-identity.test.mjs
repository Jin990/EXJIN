import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
const file = p => readFileSync(new URL('../../' + p, import.meta.url), 'utf8')
test('EXJIN display identity isolates legacy installs', () => {
  const c = JSON.parse(file('launcher/src-tauri/tauri.conf.json'))
  assert.equal(c.productName, 'EXJIN')
  assert.equal(c.app.windows[0].title, 'EXJIN')
  assert.equal(c.identifier, 'app.jin990.exjin')
  assert.equal(c.version, '0.1.5')
  assert.match(file('launcher/index.html'), /<title>EXJIN<\/title>/)
  assert.match(file('launcher/src/main.ts'), /import '\.\/exjin\.css'/)
  assert.match(file('crates/larp-overlay/src/perf/draw.rs'), /"EXJIN"/)
  assert.match(file('crates/larp-overlay/src/settings/draw.rs'), /"EXJIN \{\}"/)
})
test('benchmark respects the original platform capability gate', () => {
  const shell = file('launcher/src/shell.ts')
  assert.match(shell, /platform.actions.includes\('benchmark'\)/)
  assert.match(shell, /\['Health', 'Runtimes', 'Benchmark', 'Logs'\]/)
  assert.match(shell, /case 'Benchmark': return subTabs.System/)
})
test('installer never upgrades ExVodka in place', () => {
  const installer = file('scripts/exjin-setup.nsi')
  assert.doesNotMatch(installer, /LEGACY_NAME/)
  assert.match(installer, /StrCmp \$0 \$1 check_original blocked/)
  assert.match(installer, /exvodka\.exe" blocked/)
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
