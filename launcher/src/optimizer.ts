import { confirmAction } from './confirm'
import { setNotice } from './feedback'
import { editProfile } from './profiles'
import { applyPresetSettings } from './graphics-presets'
import { saveConfig } from './persistence'
import { state } from './state'
import type { LaunchOptions, Values } from './types'
import { esc } from './ui'
import { views } from './views'

// Manual starting point based on the user's recorded Vodka Profile 2.
// Never predict FPS, select a GPU, or modify the user's profile at startup.
export const sixGbLaunch = {
  console: 'series-s',
  resolution: '1680x1050',
  dlssPreset: 'K',
  dlssInt8: 'auto-precision',
  subrenderWorkers: 5,
  lazyPipelines: false,
  prepareMode: 'full',
  asyncCompute: true,
} satisfies Partial<LaunchOptions>

export const sixGbSettings: Readonly<Values> = {
  frame_rate: '30',
  draw_scale: '50%',
  upscaler: 'dlss',
  upscaler_mode: 'balanced',
  upscaler_sharpener: 'rcas',
  upscaler_sharpening: '0.4',
  frame_generator: 'xess',
  frame_generation: '2x',
  crowd_density: '25%',
  traffic_density: '25%',
  texture_quality: 'low',
  texture_detail: '2 levels down',
  ped_max_texture_quality: 'medium',
  ped_prop_max_texture_quality: 'medium',
  lighting_quality: 'low',
  local_shadow_quality: 'low',
  directional_shadow_quality: 'low',
  shadow_soft_shadows: 'low',
  reflection_quality: 'low',
  rt_directional_shadows: 'low',
  rt_local_shadows: 'low',
  water_quality: 'low',
  water_lighting_quality: 'low',
  water_simulation_quality: 'low',
  ray_reconstruction: 'off',
  // Raw reflections and Frame Warp cannot accompany this RR-off/XeSS mix.
  raw_reflections: 'default',
  frame_warp: 'off',
  reflex: 'boost',
  vrs_enabled: 'on',
}

let busy = false
let previous: { profile: string; created: string; dataDir: string } | undefined

function supported(): boolean {
  const hw = state.hardware
  return hw?.vendorId === 0x10de &&
    (hw.arch === 'turing' || hw.arch === 'ampere') &&
    // Some drivers report slightly less than the nominal dedicated capacity.
    (hw.vramBytes ?? 0) >= 5.5 * 2 ** 30
}

function blocked(): boolean {
  return state.hardwarePending || !state.settingsLoaded || !state.ready || !!state.coreMismatch ||
    !state.config.paths.dataDir || !!state.boot.platform.importPath || !!state.config.linux ||
    state.starting || state.stopping || !!state.process?.active || state.benchmarkActive ||
    state.runtimeBusy || state.runtimeLoading || state.modsBusy || state.updateInstalling ||
    !!state.setupBusy || state.editingProfile || state.savingCount > 0 || !!state.saveError ||
    !!state.cacheEdit || !!state.cacheWrite || !!state.colorSaveTimer || !!state.pendingPaths?.size ||
    Object.keys(state.pendingSettingWrites).length > 0
}

function identity(): string {
  return JSON.stringify([state.config.activeProfile, state.config.profiles, state.config.paths,
    state.config.launch, state.values, state.hardware])
}

function canRestore(): boolean {
  return !!previous && previous.created === state.config.activeProfile &&
    previous.dataDir === state.config.paths.dataDir &&
    (previous.profile === 'Default' || Object.hasOwn(state.config.profiles, previous.profile))
}

function profileName(): string {
  const names = [state.config.activeProfile, ...Object.keys(state.config.profiles)].map(name => name.toLowerCase())
  const base = 'RTX 6 GB'
  let name = base
  for (let n = 2; names.includes(name.toLowerCase()); n++) name = base + ' (' + n + ')'
  return name
}

function unsupportedSetting(): string | undefined {
  return Object.entries(sixGbSettings).find(([key, value]) => {
    const definition = state.definitions.get(key)
    return !definition || !definition.inProfiles || (value !== 'default' && !definition.choices.includes(value))
  })?.[0]
}

const launchLabels: Record<keyof typeof sixGbLaunch, string> = {
  console: 'Console profile', resolution: 'Output resolution', dlssPreset: 'DLSS preset',
  dlssInt8: 'DLSS INT8', subrenderWorkers: 'Rendering threads',
  lazyPipelines: 'Lazy pipeline compilation', prepareMode: 'Shader preparation',
  asyncCompute: 'Async compute',
}

function fmt(value: number | string | boolean | null): string {
  return value === null || value === 'default' ? 'Default' : value === true ? 'On' : value === false ? 'Off' : String(value)
}

export function renderSixGbPreset(): string {
  const disabled = blocked() || busy ? ' disabled' : ''
  const linux = !!state.config.linux
  const unavailable = linux || (!state.hardwarePending && !supported())
  return `<div class="callout" role="note"><div class="callout-body">
    <strong>RTX 3050 6 GB · Quality preset</strong>
    <p class="callout-text">A manual quality/stability starting point tuned for the RTX 3050 6 GB (compatible Windows RTX 20/30 cards with at least 6 GB). Balanced DLSS, XeSS 2×, reduced texture memory and crowd detail. Your existing profile stays intact.</p>
    ${unavailable ? '<p class="callout-text">Requires a Windows RTX 20/30 GPU with at least 6 GB VRAM. Other graphics presets and manual controls remain available.</p>' : ''}
    </div><button type="button" class="btn sm primary" data-action="apply-six-gb-preset"${disabled || unavailable ? ' disabled' : ''}>Review 6 GB preset</button>
    ${canRestore() ? `<button type="button" class="btn sm" data-action="restore-six-gb-preset"${disabled}>Restore previous profile</button>` : ''}
    </div>`
}

export async function runSixGbPreset(action: 'apply-six-gb-preset' | 'restore-six-gb-preset'): Promise<void> {
  if (busy || blocked()) return
  busy = true
  try {
    if (action === 'restore-six-gb-preset') {
      if (canRestore() && previous) {
        await editProfile({ kind: 'select', name: previous.profile })
        if (state.config.activeProfile === previous.profile) previous = undefined
      }
      return
    }
    if (!supported()) {
      setNotice('This fixed preset requires a detected RTX 20/30 GPU with at least 6 GB VRAM.', true)
      return
    }
    const invalid = unsupportedSetting()
    if (invalid) {
      setNotice('The 6 GB preset does not match this runtime setting: ' + invalid, true)
      return
    }

    const launchChanges = Object.entries(sixGbLaunch).filter(([key, value]) =>
      state.config.launch[key as keyof LaunchOptions] !== value)
    const settingChanges = Object.entries(sixGbSettings).filter(([key, value]) =>
      (state.values[key] ?? 'default') !== value)
    if (!launchChanges.length && !settingChanges.length) {
      setNotice('The current profile already matches the 6 GB starting point.', false)
      return
    }
    const original = state.config.activeProfile
    const next = profileName()
    const before = identity()
    const list = [
      ...launchChanges.map(([key, value]) =>
        `<li>${esc(launchLabels[key as keyof typeof sixGbLaunch])}: ${esc(fmt(state.config.launch[key as keyof LaunchOptions]))} → ${esc(fmt(value))}</li>`),
      ...settingChanges.map(([key, value]) =>
        `<li>${esc(state.definitions.get(key)?.label ?? key)}: ${esc(fmt(state.values[key] ?? 'default'))} → ${esc(fmt(value))}</li>`),
    ].join('')
    if (!await confirmAction('Review 6 GB RTX preset',
      `<p>Create a new profile named <strong>${esc(next)}</strong>, keeping <strong>${esc(original)}</strong> unchanged. The preset uses fixed values, not hardware optimization.</p>
       <p>These are the settings that will change. Other settings, folders, saves, and shader caches will not be changed by the preset. Full preparation can take longer and a resolution change can require shader compilation.</p>
       <ul>${list}</ul><p>Lower texture detail and crowd density reduce visual detail. Actual FPS and memory use must be tested on your PC. You can always return to your previous profile.</p>`,
      'Create and apply profile')) return
    if (blocked() || before !== identity()) {
      setNotice('The current profile or hardware changed during preview. Review the preset again.', true)
      return
    }

    // Clone using the normal native profile transaction first; never overwrite
    // the source profile, even if either of the later saves is unsuccessful.
    await editProfile({ kind: 'create', name: next })
    if (state.config.activeProfile !== next) return
    previous = { profile: original, created: next, dataDir: state.config.paths.dataDir }
    if (blocked()) {
      setNotice('The new profile was copied, but the launcher became busy before applying the preset. Try again after it settles.', true)
      return
    }
    // Same persistence path used by existing graphics controls; do not edit
    // settings.ini, runtime DLLs or caches directly.
    state.editingProfile = true
    views.updateChrome()
    try {
      if (launchChanges.length) {
        Object.assign(state.config.launch, sixGbLaunch)
        await saveConfig('6 GB RTX launch settings')
      }
      if (settingChanges.length) await applyPresetSettings(sixGbSettings, '6 GB RTX graphics settings')
    } finally {
      state.editingProfile = false
      state.runtimeAuto?.settled()
      views.updateChrome()
    }
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    views.refreshSettingsViewPreservingFocus()
  }
}
