import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
registerHooks({ resolve(specifier, context, next) {
  return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
}})
const { qualityResetChanges, inheritedQualityNote, INHERITED_QUALITY_KEYS } = await import('../src/exjin/quality-inheritance.ts')
const { validateConfiguration } = await import('../src/exjin/settings-validator.ts')

test('manual low and medium quality overrides are cleared independent of legacy preset signature', () => {
  const values = {global_illumination_quality: 'medium', timecycle_quality: 'low', hair_simulation_quality: 'low', texture_streaming_quality: 'medium', frame_generator: 'xess', frame_generation: '2x', draw_scale: '70%', texture_detail: '1 level down', env_weather: 'clear'}
  const copy = {...values}
  assert.deepEqual(qualityResetChanges(values, Object.keys(values)), {
    global_illumination_quality: 'default', timecycle_quality: 'default', hair_simulation_quality: 'default', texture_streaming_quality: 'default'
  })
  assert.deepEqual(values, copy)
})
test('unknown definitions, pins, inherited defaults and curated Pro values are excluded', () => {
  const values = {global_illumination_quality: 'medium', timecycle_quality: 'low', hair_simulation_quality: 'default', fur_display_quality: 'low', mirror_quality: 'high'}
  assert.deepEqual(qualityResetChanges(values, ['global_illumination_quality', 'timecycle_quality', 'hair_simulation_quality', 'mirror_quality'], {timecycle_quality:'low'}, {mirror_quality:'high'}), {global_illumination_quality:'default'})
  assert.equal(new Set(INHERITED_QUALITY_KEYS).size, INHERITED_QUALITY_KEYS.length)
})
test('inherited quality never asserts exact visual application from a write or unknown state', () => {
  const report = validateConfiguration({values: {timecycle_quality:'default', global_illumination_quality:'medium'}, launch:{console:'series-s'}, runtimeAck:{timecycle_quality:{value:'low',state:'effective'}, global_illumination_quality:{value:'medium',state:'written'}}})
  const rows = Object.fromEntries(report.readback.map(row=>[row.key,row]))
  assert.equal(rows.timecycle_quality.matches,false)
  assert.match(rows.timecycle_quality.note,/active console profile/)
  assert.equal(rows.global_illumination_quality.matches,false)
  assert.match(rows.global_illumination_quality.note,/not yet proven/)
  assert.equal(inheritedQualityNote('frame_generation','default'),undefined)
})
test('launcher control uses transactional preset/undo pipeline and guards busy process', () => {
  const read = p => readFileSync(new URL(p,import.meta.url),'utf8')
  assert.match(read('../src/pages/settings/graphics-top.ts'),/data-action="reset-inherited-quality"/)
  assert.match(read('../src/shell.ts'),/case 'reset-inherited-quality':\s+await resetInheritedQuality\(\)/)
  assert.match(read('../src/graphics-presets.ts'),/resetInheritedQuality\(\)[\s\S]+?isBusyProcess\(\)[\s\S]+?applyWithUndo\(\{ launch: \{\}, settings \}/)
  assert.match(read('../src/render.ts'),/isInheritedQualityKey\(def.key\).*Default \(console\)/)
})
