import { t } from './i18n'
import { flushPendingWrites } from './flush'
import { flushSettingWrites, forkDefaultProfile, reportSaveFailure, saveConfig } from './persistence'
import { dlssFgStackState, isNvidiaGpu, settingValue } from './render'
import { state } from './state'
import type { Config, LaunchOptions, Values } from './types'
import { views } from './views'

export type GraphicsPreset = {
  launch: Partial<LaunchOptions>
  settings: Values
}

// Keys written by EXJIN v0.1.8 ordinary graphics presets (all Page::Untested in
// crates/larp-game/src/settings.rs except none). Kept strictly for detecting
// and explicitly resetting legacy v0.1.8 overrides — v0.1.9 presets NEVER write these.
const LEGACY_QUALITY_OVERRIDE_KEYS = [
  'bvh_quality',
  'rt_directional_shadows',
  'global_illumination_quality',
  'reflection_quality',
  'mirror_quality',
  'directional_shadow_quality',
  'local_shadow_quality',
  'shadow_soft_shadows',
  'lighting_quality',
  'particle_quality',
  'subsurface_scatter_quality',
  'tessellation',
  'texture_quality',
  'volumetrics_quality',
  'water_quality',
  'alpha_transmission',
  'decal_quality',
  'deepsurface_quality',
  'fur_display_quality',
  'hair_gpu_memory_budget',
  'hair_simulation_quality',
  'texture_streaming_quality',
  'ped_max_texture_quality',
  'ped_prop_max_texture_quality',
  'pom_quality',
  'shadow_alpha_shadow_quality',
  'shadow_grass_shadows',
  'tree_quality',
  'imposter_quality',
  'vehicle_max_texture_quality',
  'volumetrics_lighting_quality',
  'water_lighting_quality',
  'water_simulation_quality',
  'water_surface_wave_sim_quality',
  'water_tessellation_quality',
  'weapon_max_texture_quality',
  'timecycle_quality',
] as const

const LEGACY_EXTRA_OVERRIDE_KEYS = [
  'full_reflections',
  'rt_lod_light_shadows',
  'rt_dynamic_shadows',
  'shadow_alpha_tinted_shadows',
  'shadow_long_shadows',
  'shadow_particle_shadows',
  'tree_tessellation_enabled',
  'volumetrics_raymarch_resolution_unclamped',
  'water_reflection_ssr',
  'map_msaa',
  'vrs_enabled',
  'async_compute_enabled',
  'damage_models_enabled',
  'decoration_resolution_shift',
  'directional_screen_space_shadow_quality',
  'vehicle_hd_count',
  'grass_lod',
  'lod_scale',
  'tex_lod_scale_global',
  'manual_mip_bias',
] as const

export const LEGACY_V018_PRESET_KEYS: readonly string[] = [
  ...LEGACY_QUALITY_OVERRIDE_KEYS,
  ...LEGACY_EXTRA_OVERRIDE_KEYS,
]

export const DRAW_SCALE_CONFLICT_KEYS = ['lod_scale', 'grass_lod', 'small_cull_threshold'] as const
export const NO_READER_KEYS = ['texture_quality', 'desired_fps', 'graphics_quality_preset', 'sharpen_intensity'] as const

type LegacyTierId = 'max-fps' | 'performance' | 'rtx-6gb' | 'balanced' | 'quality' | 'ultra-quality'
type TierLevel = 'low' | 'medium' | 'high' | 'ultra'

function legacyV018Signature(id: LegacyTierId): Values {
  const tier: TierLevel = id === 'balanced' ? 'medium'
    : id === 'quality' ? 'high'
    : id === 'ultra-quality' ? 'ultra'
    : 'low'
  const out: Values = { manual_mip_bias: '0' }
  for (const key of LEGACY_QUALITY_OVERRIDE_KEYS) out[key] = tier
  if (id === 'max-fps') {
    Object.assign(out, {
      full_reflections: 'off', rt_lod_light_shadows: 'off', rt_dynamic_shadows: 'off',
      shadow_alpha_tinted_shadows: 'off', shadow_long_shadows: 'off', shadow_particle_shadows: 'off',
      tree_tessellation_enabled: 'off', volumetrics_raymarch_resolution_unclamped: 'off',
      water_reflection_ssr: 'off', map_msaa: 'off', vrs_enabled: 'on', async_compute_enabled: 'on',
      damage_models_enabled: 'on', decoration_resolution_shift: '2',
      directional_screen_space_shadow_quality: '0', vehicle_hd_count: '0',
      grass_lod: '0.5', lod_scale: '0.5', tex_lod_scale_global: '0.5',
    })
  } else if (id === 'performance' || id === 'rtx-6gb') {
    for (const key of [
      'texture_quality', 'texture_streaming_quality', 'ped_max_texture_quality',
      'vehicle_max_texture_quality', 'weapon_max_texture_quality',
    ] as const) out[key] = 'medium'
    if (id === 'rtx-6gb') {
      out.lighting_quality = 'medium'
      out.reflection_quality = 'medium'
    }
    Object.assign(out, {
      full_reflections: 'off', rt_lod_light_shadows: 'off', rt_dynamic_shadows: 'off',
      shadow_alpha_tinted_shadows: 'off', shadow_long_shadows: 'off', shadow_particle_shadows: 'off',
      tree_tessellation_enabled: 'off', volumetrics_raymarch_resolution_unclamped: 'off',
      water_reflection_ssr: 'off', map_msaa: 'off', vrs_enabled: 'on', async_compute_enabled: 'on',
      damage_models_enabled: 'on', decoration_resolution_shift: '1',
      directional_screen_space_shadow_quality: '1', vehicle_hd_count: id === 'rtx-6gb' ? '0' : '1',
      grass_lod: '0.75', lod_scale: id === 'rtx-6gb' ? '1' : '0.75',
      tex_lod_scale_global: id === 'rtx-6gb' ? '1' : '0.75',
    })
  } else if (id === 'balanced') {
    Object.assign(out, {
      full_reflections: 'off', rt_lod_light_shadows: 'off', rt_dynamic_shadows: 'on',
      shadow_alpha_tinted_shadows: 'on', shadow_long_shadows: 'on', shadow_particle_shadows: 'off',
      tree_tessellation_enabled: 'off', volumetrics_raymarch_resolution_unclamped: 'off',
      water_reflection_ssr: 'on', map_msaa: 'on', vrs_enabled: 'off', async_compute_enabled: 'on',
      damage_models_enabled: 'on', decoration_resolution_shift: '0',
      directional_screen_space_shadow_quality: '1', vehicle_hd_count: '1',
      grass_lod: '1', lod_scale: '1', tex_lod_scale_global: '1',
    })
  } else if (id === 'quality') {
    Object.assign(out, {
      full_reflections: 'on', rt_lod_light_shadows: 'on', rt_dynamic_shadows: 'on',
      shadow_alpha_tinted_shadows: 'on', shadow_long_shadows: 'on', shadow_particle_shadows: 'on',
      tree_tessellation_enabled: 'off', volumetrics_raymarch_resolution_unclamped: 'on',
      water_reflection_ssr: 'on', map_msaa: 'on', vrs_enabled: 'off', async_compute_enabled: 'on',
      damage_models_enabled: 'on', decoration_resolution_shift: '0',
      directional_screen_space_shadow_quality: '2', vehicle_hd_count: '2',
      grass_lod: '1', lod_scale: '1', tex_lod_scale_global: '1',
    })
  } else {
    Object.assign(out, {
      full_reflections: 'on', rt_lod_light_shadows: 'on', rt_dynamic_shadows: 'on',
      shadow_alpha_tinted_shadows: 'on', shadow_long_shadows: 'on', shadow_particle_shadows: 'on',
      tree_tessellation_enabled: 'on', volumetrics_raymarch_resolution_unclamped: 'on',
      water_reflection_ssr: 'on', map_msaa: 'on', vrs_enabled: 'off', async_compute_enabled: 'on',
      damage_models_enabled: 'on', decoration_resolution_shift: '0',
      directional_screen_space_shadow_quality: '3', vehicle_hd_count: '2',
      grass_lod: '1.5', lod_scale: '1.5', tex_lod_scale_global: '1.5',
    })
  }
  return out
}

// Verified Page::Picture controls only. Frame generation, console profile,
// display resolution, theme, and advanced/untested engine overrides remain
// independent of ordinary graphics presets.
const profiles: {
  id: LegacyTierId; label: string; mode: string; draw: string; density: string
  texture: string; sharpness: string; aniso: string; hint: string
}[] = [
  { id: 'max-fps', label: 'Max FPS', mode: 'performance', draw: '50%', density: '40%',
    texture: '2 levels down', sharpness: 'sharp', aniso: 'off',
    hint: 'Verified low-cost settings for maximum FPS. Leaves console, FG, and advanced overrides untouched.' },
  { id: 'performance', label: 'Performance', mode: 'balanced', draw: '70%', density: '50%',
    texture: '1 level down', sharpness: 'sharp', aniso: 'on',
    hint: 'Higher FPS with balanced upscaling and 16x anisotropic filtering. Leaves console, FG, and advanced overrides untouched.' },
  { id: 'rtx-6gb', label: 'RTX 6GB', mode: 'performance', draw: '60%', density: '25%',
    texture: '1 level down', sharpness: 'sharp', aniso: 'on',
    hint: 'Optional 6 GB VRAM starting point (pair with Series S). Reuses the RTX 6GB profile in place and leaves console, FG, and advanced overrides untouched.' },
  { id: 'balanced', label: 'Balanced', mode: 'quality', draw: '100%', density: '75%',
    texture: 'full', sharpness: 'sharp', aniso: 'on',
    hint: 'Full draw distance and texture detail with Quality upscaling. Leaves console, FG, and advanced overrides untouched.' },
  { id: 'quality', label: 'Quality', mode: 'quality', draw: '100%', density: '100%',
    texture: 'full', sharpness: 'sharp', aniso: 'on',
    hint: 'Full density, draw distance, and textures with Quality upscaling. Leaves console, FG, and advanced overrides untouched.' },
  { id: 'ultra-quality', label: 'Ultra Quality', mode: 'ultra quality', draw: '100%', density: '125%',
    texture: 'full', sharpness: 'sharp', aniso: 'on',
    hint: 'Ultra Quality upscaling and higher crowd/traffic density for high-VRAM GPUs. Leaves console, FG, and advanced overrides untouched.' },
]

export type VramRecommendation = {
  tierGb: '4 GB' | '6 GB' | '8 GB' | '12 GB' | '16 GB+'
  presetId: LegacyTierId
  consoleHint: 'series-s' | 'series-x'
  textureDetail: string
  note: string
}

// Honest starting points only — never auto-applied and not hardware-validated
// guarantees for untested GPUs.
export function recommendedVramTier(vramBytes?: number): VramRecommendation {
  const gib = (vramBytes ?? 0) / 2 ** 30
  if (gib > 0 && gib < 5) {
    return { tierGb: '4 GB', presetId: 'max-fps', consoleHint: 'series-s', textureDetail: '2 levels down',
      note: 'Unverified starting point for 4 GB VRAM. Consider Series S, Performance upscaling, and FG Off.' }
  }
  if (gib < 7.5) {
    return { tierGb: '6 GB', presetId: 'rtx-6gb', consoleHint: 'series-s', textureDetail: '1 level down',
      note: 'Starting point for 6 GB VRAM (RTX 3050 control baseline). Consider Series S; monitor VRAM before enabling FG.' }
  }
  if (gib < 11.5) {
    return { tierGb: '8 GB', presetId: 'balanced', consoleHint: 'series-s', textureDetail: 'full',
      note: 'Starting point for 8 GB VRAM. Series S fits comfortably; Series X may be tight at higher resolutions or with FG.' }
  }
  if (gib < 15.5) {
    return { tierGb: '12 GB', presetId: 'quality', consoleHint: 'series-x', textureDetail: 'full',
      note: 'Starting point for 12 GB VRAM. Series X is typically suitable; keep an eye on headroom with Ray Reconstruction or FG.' }
  }
  return { tierGb: '16 GB+', presetId: 'ultra-quality', consoleHint: 'series-x', textureDetail: 'full',
    note: 'Starting point for 16 GB+ VRAM. Higher presets and Series X/PS5 Pro remain optional and unverified on untested cards.' }
}

// Detail overrides adapted on 2026-12-17 from recompdev/tequila v0.3.0
// (49973e7, GPL-3.0) and larp-more-better v0.6.3 (GPL-3.0-or-later).
// Only the console selector owns these detail overrides.
const proDetail: Values = {
  bvh_quality: 'ultra',
  rt_directional_shadows: 'low',
  rt_lod_light_shadows: 'on',
  rt_dynamic_shadows: 'on',
  global_illumination_quality: 'high',
  reflection_quality: 'ultra',
  full_reflections: 'on',
  mirror_quality: 'high',
  directional_shadow_quality: 'high',
  local_shadow_quality: 'high',
  shadow_soft_shadows: 'high',
  directional_screen_space_shadow_quality: '2',
  lighting_quality: 'high',
  particle_quality: 'high',
  subsurface_scatter_quality: 'high',
  tessellation: 'high',
  texture_quality: 'high',
  volumetrics_quality: 'high',
  water_quality: 'high',
  async_compute_enabled: 'on',
  damage_models_enabled: 'on',
  decal_quality: 'high',
  decoration_resolution_shift: '0',
  deepsurface_quality: 'high',
  fur_display_quality: 'high',
  hair_gpu_memory_budget: 'high',
  hair_simulation_quality: 'high',
  texture_streaming_quality: 'high',
  ped_max_texture_quality: 'ultra',
  ped_prop_max_texture_quality: 'ultra',
  pom_quality: 'high',
  shadow_alpha_shadow_quality: 'high',
  shadow_alpha_tinted_shadows: 'on',
  shadow_grass_shadows: 'high',
  shadow_long_shadows: 'on',
  shadow_particle_shadows: 'on',
  tree_tessellation_enabled: 'off',
  vehicle_max_texture_quality: 'ultra',
  vehicle_hd_count: '2',
  volumetrics_lighting_quality: 'medium',
  volumetrics_raymarch_resolution_unclamped: 'on',
  water_lighting_quality: 'high',
  water_simulation_quality: 'high',
  water_surface_wave_sim_quality: 'high',
  weapon_max_texture_quality: 'high',
  map_msaa: 'on',
  vrs_enabled: 'off',
  timecycle_quality: 'medium',
}

// Previous 0.9.0 Pro values so existing Pro profiles keep generation-specific
// ownership without flagging unchanged settings or clearing manual upgrades.
const legacyProDetail: Values = Object.fromEntries(
  Object.entries({
    ...proDetail,
    reflection_quality: 'high',
    volumetrics_quality: 'medium',
    texture_streaming_quality: 'medium',
    ped_max_texture_quality: 'high',
    ped_prop_max_texture_quality: 'high',
    weapon_max_texture_quality: 'medium',
    vrs_enabled: 'on',
  }).filter(([key]) => key !== 'full_reflections'),
)

function currentProTracked(): boolean {
  return beforePro != null
    && beforePro.profile === state.config.activeProfile
    && beforePro.dataDir === state.config.paths?.dataDir
}

function proDetailScore(detail: Values): number {
  return Object.entries(detail).filter(([key, value]) => settingValue(key) === value).length
}

function activeProDetail(): Values | undefined {
  if (state.config.launch.console !== 'series-x') return undefined
  // Pro is stored as Series X plus overrides, with no separate profile ID.
  // A majority distinguishes a customized Pro from isolated Series X tweaks.
  // Ordinary v0.1.9 presets no longer touch Pro detail keys, so a user can
  // run PS5 Pro together with any graphics preset.
  const current = proDetailScore(proDetail)
  if (currentProTracked()) {
    return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
  }
  if (settingValue('bvh_quality') !== 'ultra') {
    return undefined
  }
  const legacy = proDetailScore(legacyProDetail)
  if (legacy > current && legacy > Object.keys(legacyProDetail).length / 2) {
    return legacyProDetail
  }
  return current > Object.keys(proDetail).length / 2 ? proDetail : undefined
}

export function activeConsoleProfile() {
  if (state.config.launch.console !== 'series-x') return 'series-s'
  return activeProDetail() ? 'ps5-pro' : 'series-x'
}

export function consoleProfileEdit(id: string): GraphicsPreset {
  const pro = id === 'ps5-pro'
  const owned = pro ? proDetail : activeProDetail()
  if (!owned) {
    return { launch: { console: id }, settings: {} }
  }
  const nvidia = isNvidiaGpu()
  const dlss = nvidia && ['default', 'dlss'].includes(settingValue('upscaler'))
  const settings: Values = {
    ...owned,
    ray_reconstruction: nvidia ? 'on' : 'default',
    reflex: nvidia ? 'boost' : 'default',
  }
  if (!pro) {
    for (const [key, value] of Object.entries(settings)) {
      if (settingValue(key) !== value) delete settings[key]
      else settings[key] = key === 'reflex' && dlss ? 'on' : 'default'
    }
  }
  return { launch: { console: pro ? 'series-x' : id }, settings }
}

export function presetOverrides() {
  const pins = state.config.linux?.pins
  return (['upscaler', 'upscaler_mode', 'frame_generation'] as const).filter(key => pins?.[key])
}

export function smartFrameGeneration(enabled = true): GraphicsPreset {
  // Keep the saved unlocker preference for the next DLSS launch.
  if (!enabled) return { launch: {}, settings: { frame_generation: 'default' } }
  const multiplier = state.config.linux?.pins.frame_generation ?? '2x'
  const { provider, streamlineReady, mfgReady } = dlssFgStackState(multiplier, 'dlss')
  // Never trade away the player's neural rendering preference in an automatic preset.
  const unlock = provider === 'unlocker' && streamlineReady && mfgReady && settingValue('neural_rendering') !== 'on'
  const dlss = streamlineReady && (provider === 'native' || provider === 'int8' || unlock)
  return {
    launch: { useMfgUnlocker: unlock },
    settings: { frame_generator: dlss ? 'dlss' : 'fsr', frame_generation: '2x' },
  }
}

export function graphicsPresets() {
  const nvidia = isNvidiaGpu()
  const pins = presetOverrides()
  return profiles.map(profile => {
    const settings: Values = {
      upscaler: nvidia ? 'dlss' : 'fsr',
      upscaler_mode: profile.mode,
      texture_detail: profile.texture,
      texture_sharpness: profile.sharpness,
      anisotropic_filtering: profile.aniso,
      draw_scale: profile.draw,
      crowd_density: profile.density,
      traffic_density: profile.density,
    }
    for (const key of pins) delete settings[key]
    return { ...profile, launch: {}, settings }
  })
}

// Frame generation is independently adjustable and runtime availability can change.
export function matchesPreset({ settings }: GraphicsPreset): boolean {
  return !state.hardwarePending &&
    Object.entries(settings).every(([key, value]) =>
      key === 'frame_generation' || key === 'frame_generator' || settingValue(key) === value)
}

export function needsMoreVram(id: string): boolean {
  const bytes = state.hardware?.vramBytes
  return id === 'ps5-pro' && bytes != null && bytes > 0 && bytes < 11.5 * 2 ** 30
}

/** A preset spans launch JSON and settings.ini. Never submit the INI batch
 * until the launch write succeeds, and never let close or Play overtake it. */
export function applyPreset(
  { launch, settings }: GraphicsPreset,
  label?: string,
  stage?: () => void,
  committed?: () => void,
): Promise<boolean> {
  if (state.editingProfile) return Promise.resolve(false)
  state.editingProfile = true
  views.updateChrome?.()
  const run = async (): Promise<boolean> => {
    // Finish earlier debounced edits before taking the rollback snapshot.
    try {
      await flushPendingWrites(false)
    } catch {
      // The ordinary save queue already reports its failure. Do not begin the preset.
      return false
    }

    const oldProfile = state.config.activeProfile
    const oldProfiles = cloneProfiles(state.config.profiles)
    const oldLaunch = { ...state.config.launch }
    const oldValues = { ...state.values }
    const oldHistory = historyEntry && { ...historyEntry }
    let configSaved = false
    try {
      stage?.()
      // A settings-only preset can also cause Default to fork. Include the
      // fork in the config write above the INI write, so it is compensated
      // if the INI batch fails.
      if (state.config.activeProfile === 'Default' && Object.entries(settings)
        .some(([key, value]) => value !== 'default' && state.definitions?.get(key)?.inProfiles !== false)) {
        forkDefaultProfile()
      }
      Object.assign(state.config.launch, launch)
      if (Object.keys(launch).length || oldProfile !== state.config.activeProfile) {
        await saveConfig(Object.keys(settings).length ? undefined : label)
        configSaved = true
        await state.configQueue
      }
      const beforeFailure = state.lastSaveFailure
      const beforeError = state.saveError
      await applyPresetSettings(settings, label)
      if (state.lastSaveFailure && state.lastSaveFailure !== beforeFailure) {
        throw state.lastSaveFailure.error
      }
      if (state.saveError && state.saveError !== beforeError) throw state.saveError.message
      committed?.()
      return true
    } catch (error) {
      // saveConfig returns the raw write; its reporting queue settles afterward.
      await state.configQueue
      state.config.activeProfile = oldProfile
      state.config.profiles = oldProfiles
      state.config.launch = oldLaunch
      state.values = oldValues
      historyEntry = oldHistory
      state.pendingSettingWrites = {}
      state.settingsRequest++ // Ignore any reload started before compensation.
      if (configSaved) {
        try {
          // Restoring Default must not auto-fork into a new profile.
          await saveConfig(undefined, undefined, undefined, true)
          await state.configQueue
        } catch (rollbackError) {
          await state.configQueue
          error = `${String(error)}; ${String(rollbackError)}`
          // Disk and UI may differ. Prevent Play/updates until the launcher
          // has been restarted and its actual saved configuration reloaded.
          state.presetRollbackFailure = { error }
        }
      }
      // Never offer a retry of only one half of the failed transaction.
      reportSaveFailure(error)
      return false
    }
  }
  const work = run().finally(() => {
    state.editingProfile = false
    state.presetQueue = undefined
    state.runtimeAuto?.settled()
    views.refreshProfileControls?.()
    views.refreshSettingsViewPreservingFocus()
    views.updateChrome?.()
  })
  // The close/launch drain observes this promise without recursively calling
  // itself during the earlier-write drain above.
  state.presetQueue = work.then(() => undefined, error => { reportSaveFailure(error) })
  return work
}

export function applyPresetSettings(settings: Values, label?: string): Promise<void> {
  if (!Object.keys(settings).length) return Promise.resolve()
  for (const [key, value] of Object.entries(settings)) {
    state.pendingSettingWrites[key] = value
    if (value === 'default') delete state.values[key]
    else state.values[key] = value
  }
  return flushSettingWrites(label)
}

let historyEntry: { profile: string; dataDir: string; id?: string; undo?: GraphicsPreset } | undefined

export function clearPresetHistory(): void {
  historyEntry = undefined
}

export function presetHistory(currentId?: string) {
  if (currentId && state.settingsLoaded) {
    const { activeProfile: profile, paths: { dataDir } } = state.config
    if (historyEntry?.profile !== profile || historyEntry?.dataDir !== dataDir) {
      historyEntry = { profile, dataDir, id: currentId }
    } else historyEntry.id = currentId
  }
  if (historyEntry?.profile === state.config.activeProfile && historyEntry?.dataDir === state.config.paths.dataDir) {
    return historyEntry
  }
}

// Capture only keys owned by that action, including missing INI overrides.
export function presetUndo(edit: GraphicsPreset): GraphicsPreset {
  const launch = state.config.launch
  return {
    launch: Object.fromEntries(Object.keys(edit.launch).map(key => [key, launch[key as keyof LaunchOptions]])),
    settings: Object.fromEntries(Object.keys(edit.settings).map(key => [key, settingValue(key, 'saved')])),
  }
}

// Keep the original custom mix across tier changes and launcher restarts.
// The immediate Undo action still belongs to the most recent edit.
const sessionMixes = new Map<string, string>()

function mixKey(): string {
  const { activeProfile, paths } = state.config
  return 'vodka.custom-preset.v1:' + JSON.stringify([paths.dataDir, activeProfile])
}

function rememberCustom(undo: GraphicsPreset): void {
  const key = mixKey()
  const snapshot = JSON.stringify(undo)
  try {
    localStorage.setItem(key, snapshot)
    sessionMixes.delete(key)
  } catch {
    // Storage may be disabled. Keep restoration available during this session.
    sessionMixes.set(key, snapshot)
  }
}

export function customPreset(): GraphicsPreset | undefined {
  const key = mixKey()
  try {
    const saved = JSON.parse(sessionMixes.get(key) ?? localStorage.getItem(key) ?? 'null')
    if (!saved || typeof saved.launch !== 'object' || saved.launch === null || !saved.settings) return
    const launch: Partial<LaunchOptions> = {}
    if (typeof saved.launch.useMfgUnlocker === 'boolean') launch.useMfgUnlocker = saved.launch.useMfgUnlocker
    // Only restore keys still owned by a tier, excluding current Linux pins and legacy untested overrides.
    const settings: Values = {}
    for (const name of Object.keys(graphicsPresets()[0].settings)) {
      if (!Object.hasOwn(saved.settings, name)) continue
      const value = saved.settings[name]
      if (typeof value !== 'string' || !value || /[\r\n\0]/.test(value)) return
      settings[name] = value
    }
    if (!Object.keys(settings).length) return
    return { launch, settings }
  } catch {
    return undefined
  }
}

function ensureNamedProfile(name: string): void {
  const previous = state.config.activeProfile
  if (previous?.toLowerCase() === name.toLowerCase()) return
  const existing = Object.keys(state.config.profiles).find(
    key => key.toLowerCase() === name.toLowerCase(),
  )
  // The active profile is represented by launch + settings.ini, not by a
  // continuously updated entry in profiles. Preserve it before redirecting.
  if (previous && previous !== 'Default') {
    state.config.profiles[previous] = {
      launch: { ...state.config.launch },
      settings: Object.fromEntries(Object.entries(state.values)
        .filter(([key]) => state.definitions?.get(key)?.inProfiles !== false)),
    }
  }
  if (existing) {
    state.config.activeProfile = existing
  } else {
    state.config.profiles[name] = {
      launch: { ...state.config.launch },
      settings: { ...state.values },
    }
    state.config.activeProfile = name
  }
}

function cloneProfiles(profiles: Config['profiles'] | undefined): Config['profiles'] {
  return Object.fromEntries(
    Object.entries(profiles ?? {}).map(([name, profile]) => [name, {
      launch: { ...profile.launch },
      settings: { ...profile.settings },
    }]),
  )
}

export function applyWithUndo(edit: GraphicsPreset, label: string, tier?: string): Promise<boolean> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return Promise.resolve(false)
  let originalCustom: GraphicsPreset | undefined
  return applyPreset(edit, label, () => {
    const undo = presetUndo(edit)
    const id = tier ?? presetHistory()?.id ?? graphicsPresets().find(matchesPreset)?.id
    const leavingCustom = tier && !graphicsPresets().some(matchesPreset)
    if (tier === 'rtx-6gb') {
      ensureNamedProfile('RTX 6GB')
    } else if (state.config.activeProfile === 'Default') {
      forkDefaultProfile()
    }
    if (leavingCustom) originalCustom = undo
    historyEntry = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, id, undo }
  }, () => {
    // Updating the recovery snapshot before both writes commit would replace
    // a previously saved custom mix when the new preset actually failed.
    if (originalCustom) rememberCustom(originalCustom)
  })
}

// The saved values the console row's Pro replaced, given back once when the row leaves Pro.
// Only keys still at their Pro value use them.
let beforePro: { profile: string; dataDir: string; settings: Values } | undefined

export async function applyConsoleProfile(id: string): Promise<void> {
  if (!['series-s', 'series-x', 'ps5-pro'].includes(id)) return
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return
  const edit = consoleProfileEdit(id)
  const entering = id === 'ps5-pro' && activeConsoleProfile() !== 'ps5-pro'
  const replaced = entering ? presetUndo(edit).settings : undefined
  const { activeProfile, paths: { dataDir } } = state.config
  const leaving = id !== 'ps5-pro' && beforePro?.profile === activeProfile && beforePro.dataDir === dataDir
  if (leaving && beforePro) {
    // Only keys still at their Pro value are in the edit; edits made under Pro stay.
    for (const key of Object.keys(edit.settings)) {
      const value = beforePro.settings[key]
      if (value && value !== 'default') edit.settings[key] = value
    }
  }
  if (await applyWithUndo(edit, t('Console profile'))) {
    if (leaving) beforePro = undefined
    // After the edit, which may have forked the Default profile.
    if (replaced) beforePro = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, settings: replaced }
  }
}

export async function applyGraphicsPreset(id: string): Promise<void> {
  if (id === 'custom') {
    const saved = customPreset()
    if (saved && graphicsPresets().some(matchesPreset)) await applyWithUndo(saved, t('Custom'))
    return
  }
  const preset = graphicsPresets().find(item => item.id === id)
  if (preset) await applyWithUndo(preset, t(preset.label), id)
}

export async function undoGraphicsPreset(): Promise<void> {
  const entry = presetHistory()
  if (!entry?.undo || state.editingProfile) return
  const settings = { ...entry.undo.settings }
  for (const key of presetOverrides()) delete settings[key]
  await applyPreset({ launch: entry.undo.launch, settings }, t('Undo'), undefined, () => { entry.undo = undefined })
}

export function experimentalOverrides(): string[] {
  // A Pro profile can have extra overrides. Keep its curated detail intact.
  const owned = activeProDetail()
  return [...state.definitions.values()]
    .filter(({ advanced, key }) => advanced && settingValue(key) !== 'default' && settingValue(key) !== owned?.[key])
    .map(def => def.key)
}

export async function resetExperimental(): Promise<void> {
  const settings = Object.fromEntries(experimentalOverrides().map(key => [key, 'default']))
  await applyPreset({ launch: {}, settings }, t('Reset'))
}

export type LegacyOverrideReport = {
  matchedTier?: LegacyTierId
  matchCount: number
  tierSize: number
  exactKeys: string[]
  manualKeys: string[]
  conflictingLodKeys: string[]
  experimentalFlagKeys: string[]
  noReaderKeys: string[]
}

// Detect overrides left behind by EXJIN v0.1.8 ordinary graphics presets.
// Never mutates settings automatically and never flags curated PS5 Pro console overrides.
export function detectLegacyPresetOverrides(values?: Values): LegacyOverrideReport {
  const read = (key: string) => values ? (values[key] ?? 'default') : settingValue(key)
  const owned = activeProDetail()
  const activeKeys = LEGACY_V018_PRESET_KEYS.filter(key => {
    const val = read(key)
    return val !== 'default' && val !== '' && val !== owned?.[key]
  })
  const conflictingLodKeys = DRAW_SCALE_CONFLICT_KEYS.filter(key => {
    const val = read(key)
    return val !== 'default' && val !== '' && val !== owned?.[key]
  })
  const experimentalFlagKeys = (['vrs_enabled', 'async_compute_enabled'] as const).filter(key => {
    const val = read(key)
    return val !== 'default' && val !== '' && val !== owned?.[key]
  })
  const noReaderKeys = NO_READER_KEYS.filter(key => {
    const val = read(key)
    return val !== 'default' && val !== '' && val !== owned?.[key]
  })

  if (!activeKeys.length) {
    return {
      matchCount: 0, tierSize: 0, exactKeys: [], manualKeys: [],
      conflictingLodKeys, experimentalFlagKeys, noReaderKeys,
    }
  }

  let bestTier: LegacyTierId | undefined
  let bestMatches: string[] = []
  let bestSize = 0
  for (const profile of profiles) {
    const sig = legacyV018Signature(profile.id)
    const entries = Object.entries(sig).filter(([key, val]) => val !== owned?.[key])
    const matches = entries.filter(([key, val]) => read(key) === val).map(([key]) => key)
    if (matches.length > bestMatches.length) {
      bestTier = profile.id
      bestMatches = matches
      bestSize = entries.length
    }
  }

  // Only treat overrides as legacy-preset-owned when >= 70% of a v0.1.8 tier matches.
  // Diverged keys are preserved as manual overrides.
  const matched = bestTier && bestSize > 0 && bestMatches.length / bestSize >= 0.7
  if (!matched) {
    return {
      matchCount: bestMatches.length, tierSize: bestSize,
      exactKeys: [], manualKeys: activeKeys,
      conflictingLodKeys, experimentalFlagKeys, noReaderKeys,
    }
  }
  const exactSet = new Set(bestMatches)
  return {
    matchedTier: bestTier,
    matchCount: bestMatches.length,
    tierSize: bestSize,
    exactKeys: activeKeys.filter(key => exactSet.has(key)),
    manualKeys: activeKeys.filter(key => !exactSet.has(key)),
    conflictingLodKeys,
    experimentalFlagKeys,
    noReaderKeys,
  }
}

// Explicit, transactional, Undo-reversible reset of ONLY exact legacy v0.1.8 preset keys.
// Preserves manual customizations, console profile, FG, resolution, themes, and personal settings.
export async function resetLegacyPresetOverrides(): Promise<boolean> {
  if (state.hardwarePending || !state.settingsLoaded || state.editingProfile) return false
  const { exactKeys } = detectLegacyPresetOverrides()
  if (!exactKeys.length) return false
  const settings = Object.fromEntries(exactKeys.map(key => [key, 'default']))
  return applyWithUndo({ launch: {}, settings }, t('Reset legacy overrides'))
}

export type SettingConflict = {
  id: 'draw-scale-pinned' | 'mip-bias-override'
  keys: string[]
  message: string
}

export function detectSettingConflicts(): SettingConflict[] {
  const conflicts: SettingConflict[] = []
  const drawScale = settingValue('draw_scale')
  if (drawScale !== 'default') {
    const pinned = DRAW_SCALE_CONFLICT_KEYS.filter(key => {
      const val = settingValue(key)
      return val !== 'default' && val !== ''
    })
    if (pinned.length) {
      conflicts.push({
        id: 'draw-scale-pinned',
        keys: pinned,
        message: 'Draw distance scale is overridden by {0}. Reset those keys to Default so Draw distance controls them.',
      })
    }
  }
  const mip = settingValue('manual_mip_bias')
  if (mip !== 'default' && mip !== '' && Number(mip) !== 0) {
    conflicts.push({
      id: 'mip-bias-override',
      keys: ['manual_mip_bias'],
      message: 'Manual mip bias ({0}) overrides Texture sharpness at startup.',
    })
  }
  return conflicts
}
