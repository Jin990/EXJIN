import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { stripTypeScriptTypes } from 'node:module'
import { runInNewContext } from 'node:vm'
import { hdrSliderFields, segmentedTitleControls } from '../src/controls.ts'
import { vendor, frameGenProvider } from '../src/runtimePlan.ts'
import { optimizationPlan } from '../src/optimizer-policy.ts'

// Exercise the actual UI consumers, with the same hardware JSON shape as Rust.
const source = readFileSync(new URL('../src/render.ts', import.meta.url), 'utf8')
const functions = ['isNvidiaGpu', 'getFieldDimState', 'renderSegmentedHtml'].map(name => {
  const start = source.indexOf('function ' + name + '(')
  assert.notEqual(start, -1, name)
  const end = source.indexOf('\n}', start)
  assert.notEqual(end, -1, name)
  return source.slice(start, end + 2)
}).join('\n')
const code = stripTypeScriptTypes(functions)

const gib = 2 ** 30
const rtx = { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', vendorId: 0x10de,
  arch: 'ampere', vramBytes: 6 * gib, os: 'Windows 11', logicalCores: 12,
  additionalAdapters: [{ gpu: 'Intel UHD Graphics', vramBytes: 128 * 2 ** 20 }] }
const intel = { ...rtx, gpu: 'Intel UHD Graphics', vendorId: 0x8086,
  arch: 'unknown', vramBytes: 128 * 2 ** 20 }
function fixture(hardware) {
  const values = { upscaler: 'dlss', frame_generation: '2x', frame_generator: 'xess', ray_reconstruction: 'off' }
  const state = { hardware, hardwarePending: false, config: { launch: {} }, definitions: new Map() }
  const context = { state, vendor, frameGenProvider, hdrSliderFields, t: String,
    settingValue: key => values[key], renderChoices: (_kind, _key, _label, current, options) => ({ current, options }) }
  runInNewContext(code, context)
  return { context, state, values }
}

test('RTX selected on hybrid laptop restores DLSS, Reflex, INT8 and reconstruction controls', () => {
  const { context, values } = fixture(rtx)
  assert.equal(context.isNvidiaGpu(), true)
  for (const key of ['dlssPreset', 'ray_reconstruction', 'reflex', 'dlssInt8']) {
    assert.equal(context.getFieldDimState(key).disabled, false, key)
  }
  const up = context.renderSegmentedHtml('setting', 'upscaler', values.upscaler, segmentedTitleControls.upscaler)
  assert.equal(up.current, 'dlss')
  assert.ok(up.options.some(option => option.value === 'dlss'))
  const gen = context.renderSegmentedHtml('setting', 'frame_generator', values.frame_generator, segmentedTitleControls.frame_generator)
  assert.equal(gen.current, 'xess')
  assert.ok(gen.options.some(option => option.value === 'dlss'))
  assert.equal(context.getFieldDimState('frame_generator').disabled, false)
  assert.equal(context.getFieldDimState('rrPreset').disabled, true)
  values.ray_reconstruction = 'on'
  assert.equal(context.getFieldDimState('rrPreset').disabled, false)
  assert.equal(context.getFieldDimState('dlssPreset').disabled, true)
  assert.equal(context.getFieldDimState('raw_reflections').disabled, false)
  assert.equal(values.upscaler, 'dlss')
  const launch = { subrenderWorkers: 8, lazyPipelines: true, prepareMode: 'fast', dlssPreset: 'K' }
  const before = structuredClone(launch)
  assert.ok(optimizationPlan({ hardware: rtx, ramBytes: 16 * gib }, launch).length)
  assert.deepEqual(launch, before)
})

test('Intel-only or unsupported GPU does not falsely enable NVIDIA capabilities', () => {
  for (const hardware of [intel, { ...rtx, gpu: null, vendorId: null, arch: 'unknown', vramBytes: null }]) {
    const { context, values } = fixture(hardware)
    assert.equal(context.isNvidiaGpu(), false)
    for (const key of ['dlssPreset', 'ray_reconstruction', 'reflex', 'dlssInt8']) {
      assert.equal(context.getFieldDimState(key).disabled, true, key)
    }
    const up = context.renderSegmentedHtml('setting', 'upscaler', values.upscaler, segmentedTitleControls.upscaler)
    assert.ok(!up.options.some(option => option.value === 'dlss'))
    const gen = context.renderSegmentedHtml('setting', 'frame_generator', values.frame_generator, segmentedTitleControls.frame_generator)
    assert.ok(!gen.options.some(option => option.value === 'dlss'))
    assert.equal(values.upscaler, 'dlss', 'display filtering must not overwrite a saved choice')
  }
})
