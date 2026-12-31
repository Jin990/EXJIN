import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
registerHooks({ resolve(specifier, context, next) {
  return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
}})
const { ADVANCED_SETTINGS_SCHEMA, getAdvancedSetting, validateAdvancedSettingValue,
  resolveRequestedValue, buildNextPrefs, defaultAdvancedPrefs } = await import('../src/exjin/advanced-settings-schema.ts')
const { renderAdvancedSettingRow } = await import('../src/exjin/control-renderer.ts')
const { validateConfiguration } = await import('../src/exjin/settings-validator.ts')
const source = path => readFileSync(new URL(path, import.meta.url), 'utf8')

test('every advertised prefs option validates and roundtrips without resetting other preferences', () => {
  let count = 0
  for (const def of ADVANCED_SETTINGS_SCHEMA.filter(s => s.storage === 'prefs')) {
    for (const opt of def.options) {
      const validated = validateAdvancedSettingValue(def.id, opt.value)
      assert.equal(validated.ok, true, def.id + ' ' + opt.value)
      const initial = {...defaultAdvancedPrefs(), telemetryEnabled: true, timeHour: 18.5, weatherMode: 'rain'}
      const next = buildNextPrefs(initial, def.id, validated.value)
      assert.equal(resolveRequestedValue(def, next, {}), validated.value, def.id)
      if (def.id !== 'env_weather') assert.equal(next.weatherMode, 'rain')
      if (def.id !== 'env_time_hour') assert.equal(next.timeHour, 18.5)
      count++
    }
  }
  assert.ok(count >= 30)
})
test('custom decimal time stays valid at midnight boundary and preserves fractional hours', () => {
  const def = getAdvancedSetting('env_time_hour')
  for (const raw of ['0', '18.5', '23.999']) {
    const validated = validateAdvancedSettingValue(def.id, raw)
    assert.equal(validated.ok, true)
    const p = buildNextPrefs({...defaultAdvancedPrefs(), timeMode: 'custom'}, def.id, validated.value)
    assert.equal(resolveRequestedValue(def, p, {}), raw)
    const rows = validateConfiguration({values: {}, launch: {}, runtimePrefs: p}).readback
    assert.equal(rows.find(r => r.key === def.id).saved, raw)
    assert.match(renderAdvancedSettingRow(def, raw, null, false, true), /max="23\.999"/)
  }
  for (const raw of ['', ' ', '-1', '24', '23.9999', 'NaN']) {
    assert.equal(validateAdvancedSettingValue(def.id, raw).ok, false, raw)
  }
  assert.match(source('../src-tauri/src/exjin.rs'), /format!\("\{:\.3\}", prefs\.time_hour\)/)
})
test('advanced and advisor save paths use the shared persistence writer and block uninitialized preference edits', () => {
  const advanced = source('../src/pages/advanced-test.ts')
  const control = source('../src/control-center.ts')
  const persistence = source('../src/persistence.ts')
  assert.doesNotMatch(advanced, /invoke\('save_settings'/)
  assert.doesNotMatch(control, /invoke\('save_settings'/)
  assert.match(persistence, /invoke<Values>\('save_settings', \{ dataDir, changes: batch \}\)/)
  assert.match(advanced, /return prefsLoaded && !prefsLoading && !savingAdvanced/)
  assert.match(advanced, /if \(!canEditAdvanced\(\)\) return/)
  assert.match(control, /activeTab === 'telemetry' \|\| activeTab === 'validator'/)
})
