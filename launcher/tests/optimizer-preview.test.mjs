import test from 'node:test'
import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'

const mocked = {
  './confirm': 'export const confirmAction = (...args) => globalThis.mock.confirm(...args)',
  './profiles': 'export const editProfile = (...args) => globalThis.mock.profile(...args)',
  './graphics-presets': 'export const applyPresetSettings = (...args) => globalThis.mock.settings(...args)',
  './persistence': 'export const saveConfig = (...args) => globalThis.mock.save(...args)',
  './state': 'export const state = globalThis.mock.state',
  './feedback': 'export const setNotice = (...args) => globalThis.mock.notice(...args)',
  './ui': 'export const esc = value => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;")',
  './views': 'export const views = { refreshSettingsViewPreservingFocus() {}, updateChrome() {} }',
}
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith('/optimizer.ts') && Object.hasOwn(mocked, specifier)) {
      return { url: 'data:text/javascript,' + encodeURIComponent(mocked[specifier]), shortCircuit: true }
    }
    return next(specifier, context)
  },
})

const hw = { os: 'Windows 11', gpu: 'RTX 3050 Laptop', arch: 'ampere',
  vendorId: 0x10de, logicalCores: 12, vramBytes: 6 * 2 ** 30, driverVersion: 'test' }
const baseline = { subrenderWorkers: 8, lazyPipelines: true, prepareMode: 'fast', console: 'series-x',
  resolution: '1920x1080', dlssPreset: 'E', rrPreset: 'auto', dlssInt8: 'off', asyncCompute: false,
  dstorageCacheGb: 4, dsInput: 'sdl', useMfgUnlocker: false }
const fixtureValues = { upscaler: 'dlss', upscaler_mode: 'quality', ray_reconstruction: 'on',
  raw_reflections: 'on', frame_generation: '2x', frame_warp: 'on', controller_light_bar: 'on', gamma: '20' }
const fixturePaths = { dataDir: 'fixture-data', larpExe: 'fixture-exjin', cacheDir: 'fixture-cache', gameDir: 'fixture-game' }
const state = {}
let writes, body, notice, actions
globalThis.mock = { state,
  confirm: async () => false,
  save: async () => { writes++ },
  settings: async (changes) => {
    writes++
    for (const [key, value] of Object.entries(changes)) {
      if (value === 'default') delete state.values[key]
      else state.values[key] = value
    }
  },
  profile: async action => {
    actions.push(action)
    state.config.profiles[state.config.activeProfile] = {
      launch: structuredClone(state.config.launch), settings: structuredClone(state.values),
    }
    state.config.activeProfile = action.name
    if (action.kind === 'select') {
      state.config.launch = structuredClone(state.config.profiles[action.name].launch)
      state.values = structuredClone(state.config.profiles[action.name].settings)
    }
  },
  notice: message => { notice = String(message) },
}
const { runSixGbPreset, renderSixGbPreset, sixGbSettings, sixGbLaunch } = await import('../src/optimizer.ts')
const apply = () => runSixGbPreset('apply-six-gb-preset')

function reset() {
  for (const key of Object.keys(state)) delete state[key]
  Object.assign(state, {
    ready: true, settingsLoaded: true, hardwarePending: false, hardware: hw, boot: { platform: {} },
    config: { activeProfile: 'Custom', paths: structuredClone(fixturePaths), launch: {...baseline},
      profiles: { 'Other profile': { launch: {...baseline}, settings: { upscaler: 'fsr' } } } },
    values: {...fixtureValues}, pendingSettingWrites: {}, savingCount: 0,
    definitions: new Map(Object.entries(sixGbSettings).map(([key, value]) =>
      [key, { label: key, choices: [value], inProfiles: true }])),
  })
  writes = 0; body = ''; notice = ''; actions = []
  globalThis.mock.confirm = async () => false
}

test('manual preset appears separately, and rendering/cancellation never saves', async () => {
  reset()
  assert.match(renderSixGbPreset(), /RTX 3050 6 GB · Quality preset/)
  assert.match(renderSixGbPreset(), /data-action="apply-six-gb-preset"/)
  assert.doesNotMatch(renderSixGbPreset(), /auto-optimize|Auto optimiz/i)
  globalThis.mock.confirm = async (_heading, html) => { body = html; return false }
  await apply()
  assert.match(body, /Create a new profile/)
  assert.match(body, /crowd_density: Default → 25%/)
  assert.match(body, /upscaler_mode: quality → balanced/)
  assert.equal(writes, 0)
  assert.deepEqual(actions, [])
  assert.deepEqual(state.config.launch, baseline)
  assert.deepEqual(state.values, fixtureValues)
})
test('intervening change during confirmation rejects stale preview', async () => {
  reset()
  globalThis.mock.confirm = async () => { state.values.ray_reconstruction = 'off'; return true }
  await apply()
  assert.equal(writes, 0)
  assert.deepEqual(actions, [])
  assert.match(notice, /changed during preview/)
})
test('explicit apply creates named profile, preserves original and unrelated settings; restore works', async () => {
  reset()
  globalThis.mock.confirm = async () => true
  await apply()
  assert.deepEqual(actions, [{ kind: 'create', name: 'RTX 6 GB' }])
  assert.equal(writes, 2)
  assert.equal(state.config.activeProfile, 'RTX 6 GB')
  assert.deepEqual(state.config.launch, { ...baseline, ...sixGbLaunch })
  const expected = {...fixtureValues, ...sixGbSettings}
  delete expected.raw_reflections
  assert.deepEqual(state.values, expected)
  assert.deepEqual(state.config.profiles.Custom, { launch: baseline, settings: fixtureValues })
  assert.deepEqual(state.config.paths, fixturePaths)
  assert.equal(state.values.controller_light_bar, 'on')
  assert.equal(state.values.gamma, '20')
  assert.equal(state.config.launch.dstorageCacheGb, 4)
  assert.match(renderSixGbPreset(), /Restore previous profile/)
  state.values.crowd_density = '40%' // later manual edit preserved on cloned profile
  await runSixGbPreset('restore-six-gb-preset')
  assert.equal(state.config.activeProfile, 'Custom')
  assert.deepEqual(state.config.launch, baseline)
  assert.deepEqual(state.values, fixtureValues)
  assert.equal(state.config.profiles['RTX 6 GB'].settings.crowd_density, '40%')
  assert.equal(writes, 2)
})
test('already matched does not create another profile or write', async () => {
  reset()
  state.config.launch = { ...baseline, ...sixGbLaunch }
  state.values = { ...fixtureValues, ...sixGbSettings }
  delete state.values.raw_reflections
  globalThis.mock.confirm = async () => { assert.fail('unexpected confirmation') }
  await apply()
  assert.match(notice, /already matches/)
  assert.equal(writes, 0)
  assert.deepEqual(actions, [])
})
test('unsupported detected adapter, absent schema choice, game running or pending save refuse safely', async () => {
  for (const change of [
    () => { state.hardware = { ...hw, vendorId: 0x8086, arch: 'unknown' } },
    () => { state.definitions.delete('crowd_density') },
    () => { state.definitions.get('upscaler_mode').choices = ['quality'] },
    () => { state.process = { active: true } },
    () => { state.saveError = { message: 'fixture' } },
    () => { state.pendingSettingWrites.upscaler = 'fsr' },
  ]) {
    reset()
    change()
    globalThis.mock.confirm = async () => { assert.fail('unexpected confirmation') }
    await apply()
    assert.equal(writes, 0)
    assert.deepEqual(actions, [])
  }
})
test('never overwrites existing named profile with case-insensitive conflict', async () => {
  reset()
  state.config.profiles['rtx 6 gb'] = { launch: {...baseline}, settings: { upscaler: 'xess' } }
  globalThis.mock.confirm = async () => true
  await apply()
  assert.equal(state.config.activeProfile, 'RTX 6 GB (2)')
  assert.equal(state.config.profiles['rtx 6 gb'].settings.upscaler, 'xess')
})

test('profile creation failure cannot overwrite original launch or graphics', async () => {
  reset()
  const create = globalThis.mock.profile
  globalThis.mock.profile = async () => { /* native transaction would report its own error */ }
  try {
    globalThis.mock.confirm = async () => true
    await apply()
    assert.equal(state.config.activeProfile, 'Custom')
    assert.deepEqual(state.config.launch, baseline)
    assert.deepEqual(state.values, fixtureValues)
    assert.equal(writes, 0)
  } finally {
    globalThis.mock.profile = create
  }
})

test('launch persistence failure leaves the prior profile intact and skips graphics persistence', async () => {
  reset()
  const save = globalThis.mock.save
  globalThis.mock.save = async () => { throw new Error('fixture save failed') }
  try {
    globalThis.mock.confirm = async () => true
    await apply()
    assert.match(notice, /fixture save failed/)
    assert.equal(state.config.activeProfile, 'RTX 6 GB')
    assert.deepEqual(state.config.profiles.Custom, { launch: baseline, settings: fixtureValues })
    assert.deepEqual(state.values, fixtureValues)
    assert.equal(state.editingProfile, false)
    await runSixGbPreset('restore-six-gb-preset')
    assert.deepEqual(state.config.launch, baseline)
    assert.equal(writes, 0)
  } finally {
    globalThis.mock.save = save
  }
})
