import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
const file = p => readFileSync(new URL('../../' + p, import.meta.url), 'utf8')
test('EXJIN display identity preserves install compatibility', () => {
  const c = JSON.parse(file('launcher/src-tauri/tauri.conf.json'))
  assert.equal(c.productName, 'EXJIN')
  assert.equal(c.app.windows[0].title, 'EXJIN')
  assert.equal(c.identifier, 'app.jin990.exvodka')
  assert.equal(c.version, '0.1.5')
  assert.match(file('launcher/index.html'), /<title>EXJIN<\/title>/)
  assert.match(file('launcher/src/main.ts'), /import '\.\/exjin\.css'/)
  assert.match(file('crates/larp-overlay/src/perf/draw.rs'), /"EXJIN"/)
  assert.match(file('crates/larp-overlay/src/settings/draw.rs'), /"EXJIN \{\}"/)
})
test('benchmark is absent from normal navigation and legacy link falls back', () => {
  const shell = file('launcher/src/shell.ts')
  assert.match(shell, /return \['Health', 'Runtimes', 'Logs'\]/)
  assert.match(shell, /case 'Benchmark': return 'System'/)
  assert.doesNotMatch(shell, /\['Health', 'Runtimes', 'Benchmark', 'Logs'\]/)
})

test('new build, packaging and launcher agree on executable names', () => {
  assert.match(file('apps/larp/Cargo.toml'), /name = "exjin"/)
  assert.match(file('scripts/build-release.ps1'), /'exjin-launcher\.exe'/)
  assert.match(file('scripts/build-release.ps1'), /'EXJIN-Setup\.exe'/)
  assert.match(file('launcher/src-tauri/src/updater.rs'), /ASSET_NAME: &str = "exjin-win64\.zip"/)
  assert.match(file('launcher/src-tauri/src/config.rs'), /eq_ignore_ascii_case\("exvodka\.exe"\)/)
  assert.match(file('launcher/src-tauri/src/config.rs'), /parent\.join\("exjin\.exe"\)/)
})
