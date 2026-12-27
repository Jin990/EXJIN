import test from 'node:test'
import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'

registerHooks({
  resolve(specifier, context, next) {
    return next(['./controls', './budget', './optimizer-policy'].includes(specifier) ? specifier + '.ts' : specifier, context)
  },
})
const { graphicsAdvice } = await import('../src/optimizer-advice.ts')
const gib = 2 ** 30
const hardware = { os: 'Windows 11', gpu: 'RTX 3050 Laptop GPU', arch: 'ampere',
  vendorId: 0x10de, logicalCores: 12, vramBytes: 6*gib, driverVersion: 'test',
  displayWidth: 1920, displayHeight: 1080 }
const config = { launch: { console: 'series-s', resolution: '1920x1080', dlssPreset: 'K',
  rrPreset: 'auto', dlssInt8: 'off', streamBudget: null, cardBudget: null, keptMipsMb: null } }
const values = { upscaler: 'dlss', upscaler_mode: 'balanced', texture_detail: 'full',
  frame_generation: '2x', frame_generator: 'xess', ray_reconstruction: 'on' }
const probe = { hardware, ramBytes: 16*gib }

test('6 GiB advice evaluates the actual profile, never mutates settings or proposes changing console or FG', () => {
  const snapshot = structuredClone({ config, values })
  const advice = graphicsAdvice(probe, config, values)
  assert.equal(advice.fit.verdict, 'over')
  assert.ok(advice.changes.length > 0)
  assert.ok(advice.result.estimated_gb < advice.fit.estimated_gb)
  assert.ok(!advice.changes.some(c => ['console', 'frame_generation', 'frame_generator', 'resolution'].includes(c.key)))
  assert.equal(new Set(advice.changes.map(c => c.key)).size, advice.changes.length)
  for (const c of advice.changes) assert.equal(c.before, config.launch[c.key] ?? values[c.key] ?? 'default')
  assert.deepEqual({ config, values }, snapshot)
})

test('a high-memory profile that fits is not overwritten', () => {
  const advice = graphicsAdvice({ ...probe, hardware: { ...hardware, vramBytes: 16*gib } }, config, values)
  assert.equal(advice.fit.verdict, 'fits')
  assert.deepEqual(advice.changes, [])
})

test('unknown and mismatched hardware produce no graphics recommendations', () => {
  for (const update of [{ arch: 'unknown' }, { vendorId: 0x8086 }, { vramBytes: null }, { os: 'Linux' }]) {
    assert.deepEqual(graphicsAdvice({ ...probe, hardware: { ...hardware, ...update } }, config, values).changes, [])
  }
  assert.deepEqual(graphicsAdvice({ ...probe, ramBytes: null }, config, values).changes, [])
})
test('different active settings yield a different memory estimate, not a hard-coded laptop preset', () => {
  const a = graphicsAdvice(probe, config, values)
  const b = graphicsAdvice(probe, config, { ...values, ray_reconstruction: 'off', texture_detail: '2 levels down' })
  assert.ok(b.fit.estimated_gb < a.fit.estimated_gb)
  assert.ok(!b.changes.some(c => c.key === 'ray_reconstruction'))
})
