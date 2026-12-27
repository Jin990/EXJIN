import test from 'node:test'
import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'

const mocked = {
  './confirm': 'export const confirmAction = (...args) => globalThis.mock.confirm(...args)',
  './persistence': 'export const saveConfig = (...args) => globalThis.mock.save(...args)',
  './state': 'export const state = globalThis.mock.state',
  './feedback': 'export const setNotice = (...args) => globalThis.mock.notice(...args)',
  './ui': 'export const esc = value => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;")',
  './views': 'export const views = { refreshSettingsViewPreservingFocus() {} }',
  '@tauri-apps/api/core': 'export const invoke = (...args) => globalThis.mock.invoke(...args)',
}
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith('/optimizer.ts') && Object.hasOwn(mocked, specifier)) {
      return { url: 'data:text/javascript,' + encodeURIComponent(mocked[specifier]), shortCircuit: true }
    }
    return next(['./controls', './budget', './optimizer-policy', './optimizer-advice'].includes(specifier) ? specifier + '.ts' : specifier, context)
  },
})
const gib = 2 ** 30
const hw = { hardware: { os: 'Windows 11', gpu: 'RTX 3050 Laptop', arch: 'ampere',
  vendorId: 0x10de, logicalCores: 12, vramBytes: 6*gib, driverVersion: 'test' }, ramBytes: 16*gib }
const baseline = { subrenderWorkers: 8, lazyPipelines: true, prepareMode: 'fast', console: 'series-s',
  resolution: '1920x1080', dlssPreset: 'K', rrPreset: 'auto', dlssInt8: 'off' }
const state = { ready: true, settingsLoaded: true, hardwarePending: false, boot: { platform: {} },
  config: { activeProfile: 'Custom', paths: { dataDir: 'fixture-data', larpExe: 'fixture-exjin' }, launch: {...baseline} },
  values: { upscaler: 'dlss', upscaler_mode: 'balanced', ray_reconstruction: 'on', frame_generation: '2x' },
  pendingSettingWrites: {}, savingCount: 0, definitions: new Map() }
let writes = 0, body = '', notice = ''
globalThis.mock = { state, invoke: async () => hw, confirm: async () => false,
  save: async () => { writes++ }, notice: message => { notice = String(message) } }
const { runOptimizer } = await import('../src/optimizer.ts')

test('preview cancellation refreshes stale Intel facts, remains read-only and lists optional graphics changes', async () => {
  state.hardware = { gpu: 'Intel UHD Graphics', vendorId: 0x8086, arch: 'unknown', vramBytes: 128 * 2 ** 20 }
  const values = structuredClone(state.values)
  globalThis.mock.confirm = async (_heading, html) => { body = html; return false }
  await runOptimizer('auto-optimize')
  assert.match(body, /Optional graphics trade-offs \(not applied\)/)
  assert.match(body, /Quality-preserving launch adjustments/)
  assert.equal(writes, 0)
  assert.deepEqual(state.config.launch, baseline)
  assert.deepEqual(state.values, values)
  assert.deepEqual(state.hardware, hw.hardware)
})
test('changed graphics during preview reject the stale apply', async () => {
  globalThis.mock.confirm = async () => { state.values.ray_reconstruction = 'off'; return true }
  await runOptimizer('auto-optimize')
  assert.equal(writes, 0)
  assert.match(notice, /changed during preview/)
  state.values.ray_reconstruction = 'on'
})
test('confirmed apply and undo preserve the current graphics and unrelated launch settings', async () => {
  globalThis.mock.confirm = async () => true
  const values = structuredClone(state.values)
  await runOptimizer('auto-optimize')
  assert.equal(writes, 1)
  assert.deepEqual(state.config.launch, { ...baseline, subrenderWorkers: 5, lazyPipelines: false, prepareMode: 'full' })
  assert.deepEqual(state.values, values)
  state.config.launch.subrenderWorkers = 6 // manual edit after applying
  await runOptimizer('undo-optimizer')
  assert.equal(writes, 2)
  assert.deepEqual(state.config.launch, { ...baseline, subrenderWorkers: 6 })
  assert.deepEqual(state.values, values)
})
test('playing or a pending save prevents tuning', async () => {
  for (const busy of [{ process: { active: true } }, { saveError: { message: 'fixture' } }]) {
    Object.assign(state, busy)
    await runOptimizer('auto-optimize')
    assert.equal(writes, 2)
    for (const k of Object.keys(busy)) delete state[k]
  }
})


test('matching launch settings are clearly reported without a write', async () => {
  const previous = structuredClone(state.config.launch)
  const values = structuredClone(state.values)
  state.config.launch = { ...baseline, subrenderWorkers: 5, lazyPipelines: false, prepareMode: 'full' }
  const before = structuredClone(state.config.launch)
  globalThis.mock.confirm = async (_heading, html, action) => {
    assert.equal(action, 'Close')
    body = html
    return true
  }
  const beforeWrites = writes
  await runOptimizer('auto-optimize')
  assert.match(body, /already match the hardware-based recommendations/)
  assert.equal(writes, beforeWrites)
  assert.deepEqual(state.config.launch, before)
  assert.deepEqual(state.values, values)
  state.config.launch = previous
})

test('changed fresh hardware refreshes restrictions and rejects stale apply', async () => {
  const unknown = { ...hw, hardware: { ...hw.hardware, gpu: null, vendorId: null, arch: 'unknown', vramBytes: null } }
  let calls = 0
  globalThis.mock.invoke = async () => ++calls === 1 ? hw : unknown
  globalThis.mock.confirm = async () => true
  const before = structuredClone(state.config.launch)
  const beforeWrites = writes
  await runOptimizer('auto-optimize')
  assert.equal(calls, 2)
  assert.equal(writes, beforeWrites)
  assert.deepEqual(state.config.launch, before)
  assert.deepEqual(state.hardware, unknown.hardware)
  assert.match(notice, /changed during preview/)
  globalThis.mock.invoke = async () => hw
})
