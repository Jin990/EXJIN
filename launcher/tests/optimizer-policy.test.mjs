import test from 'node:test'
import assert from 'node:assert/strict'
import { optimizationPlan } from '../src/optimizer-policy.ts'

const gib = 2 ** 30
const hardware = {
  os: 'Windows 11', gpu: 'RTX 3050 Laptop', arch: 'ampere', vendorId: 0x10de,
  logicalCores: 12, vramBytes: 6 * gib, additionalAdapters: [{ gpu: 'Intel UHD', vramBytes: 128 * 2 ** 20 }],
}
const probe = { hardware, ramBytes: 16 * gib }
const launch = { subrenderWorkers: 8, lazyPipelines: true, prepareMode: 'fast', console: 'series-s',
  resolution: '1680x1050', cardBudget: 5000, streamBudget: 1152, keptMipsMb: 512,
  rt: 'hardware', dlssPreset: 'K', dlssInt8: 'off' }
test('6 GiB hybrid laptop keeps visual and memory settings untouched', () => {
  const original = structuredClone(launch)
  assert.deepEqual(optimizationPlan(probe, launch), [
    { key: 'subrenderWorkers', before: 8, after: 5 },
    { key: 'lazyPipelines', before: true, after: false },
    { key: 'prepareMode', before: 'fast', after: 'full' },
  ])
  assert.deepEqual(launch, original)
})
test('lower RAM and thread counts use upstream Auto; never force full prep', () => {
  for (const [ramBytes, logicalCores] of [[8*gib, 12], [16*gib, 8]]) {
    const plan = optimizationPlan({ ramBytes, hardware: { ...hardware, logicalCores } }, launch)
    assert.equal(plan[0].after, 0)
    if (ramBytes < 14*gib) assert.equal(plan.length, 1)
  }
})
test('unknown, integrated, software, Linux or underspecified hardware makes no edits', () => {
  for (const hw of [
    { arch: 'unknown' }, { gpu: null }, { vendorId: null }, { vramBytes: 0 },
    { vramBytes: 2*gib }, { logicalCores: 0 }, { os: 'Linux' }, { logicalCores: NaN },
  ]) assert.deepEqual(optimizationPlan({ ...probe, hardware: { ...hardware, ...hw } }, launch), [])
  assert.deepEqual(optimizationPlan({ ...probe, ramBytes: null }, launch), [])
})
test('large systems are capped at supported thread choices and identical plan is a no-op', () => {
  assert.equal(optimizationPlan({ ...probe, hardware: { ...hardware, logicalCores: 64 } },
    {...launch, subrenderWorkers: 5})[0].after, 8)
  assert.deepEqual(optimizationPlan(probe, {...launch, subrenderWorkers: 5, lazyPipelines: false, prepareMode: 'full'}), [])
})
