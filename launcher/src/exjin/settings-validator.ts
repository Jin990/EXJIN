// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Validates launcher + settings.ini configurations for conflicts, unsupported
// hardware options, untested/no-reader engine overrides, and performance risks,
// and produces honest saved/launch/effective readback records.

import type { Definition, Hardware, LaunchOptions, Values } from '../types'
import { analyzeHardwareCapabilities } from './hardware-advisor'
import { runtimeAckFor, runtimeValuesMatch } from './settings-readback'
import { INHERITED_QUALITY_KEYS, inheritedQualityNote } from './quality-inheritance'
import { formatCustomHour } from './advanced-settings-schema'

export type ValidationSeverity = 'error' | 'warning' | 'info'
export type ValidationCategory = 'conflict' | 'unsupported' | 'experimental' | 'no-reader' | 'performance' | 'visual'

export interface ValidationFinding {
  id: string
  severity: ValidationSeverity
  category: ValidationCategory
  keys: string[]
  summary: string
  explanation: string
  suggestedFix?: string
}

export type TimingClass = 'live' | 'frame-reset' | 'next-launch' | 'unknown'

export interface ConfigReadbackEntry {
  key: string
  source: 'settings.ini' | 'launch.json' | 'exjin-prefs.json'
  saved: string
  effective: string
  timing: TimingClass
  matches: boolean
  ackState?: 'received' | 'written' | 'applied' | 'effective' | 'pending_reset' | 'pending_restart' | 'unsupported' | 'unknown'
  note?: string
}

export interface ValidationReport {
  findings: ValidationFinding[]
  readback: ConfigReadbackEntry[]
  counts: Record<ValidationSeverity, number>
}

export const NO_READER_SETTING_KEYS = [
  'texture_quality',
  'desired_fps',
  'graphics_quality_preset',
  'sharpen_intensity',
] as const

const DRAW_SCALE_LOCK_KEYS = ['lod_scale', 'grass_lod', 'small_cull_threshold'] as const

const isActive = (val: string | undefined): boolean =>
  val !== undefined && val !== '' && val !== 'default'

export function validateConfiguration(input: {
  values: Values
  launch: Partial<LaunchOptions>
  hardware?: Hardware
  definitions?: Iterable<Definition>
  activeRun?: boolean
  runtimeEffective?: Values
  runtimeAck?: Record<string, { value: string; state: string; raw?: string }>
  runtimeAckSessionId?: string | null
  activeSessionId?: string | null
  runtimeAckSeq?: number | null
  telemetryActive?: boolean | null
  runtimePrefs?: {
    telemetryEnabled?: boolean
    adaptivePolicy?: string
    telemetryWindow?: number
    translationMode?: string
    pcHeapMb?: string
    framePacingMode?: string
    streamPolicy?: string
    gpuTimestamps?: boolean
    weatherMode?: string
    timeMode?: string
    timeHour?: number
    timeFreeze?: boolean
  }
}): ValidationReport {
  const { values, launch, hardware, activeRun = false, runtimeEffective } = input
  const caps = analyzeHardwareCapabilities(hardware)
  const findings: ValidationFinding[] = []
  const get = (key: string) => values[key] ?? 'default'

  // 1. Conflicting settings
  if (isActive(get('draw_scale'))) {
    const pinned = DRAW_SCALE_LOCK_KEYS.filter(key => isActive(get(key)))
    if (pinned.length) {
      findings.push({
        id: 'draw-scale-blocked',
        severity: 'warning',
        category: 'conflict',
        keys: ['draw_scale', ...pinned],
        summary: 'Draw distance is overridden by explicit LOD keys',
        explanation: `apply_draw_scale() skips any field with an explicit value. Active override(s): ${pinned.join(', ')}.`,
        suggestedFix: 'Reset those LOD keys to Default so Draw distance controls them uniformly.',
      })
    }
  }

  const mip = get('manual_mip_bias')
  if (isActive(mip) && Number(mip) !== 0) {
    findings.push({
      id: 'mip-bias-overrides-sharpness',
      severity: 'warning',
      category: 'conflict',
      keys: ['manual_mip_bias', 'texture_sharpness'],
      summary: 'Manual mip bias overrides Texture sharpness',
      explanation: `manual_mip_bias (${mip}) disables the upscaler sharp mip bias path at startup.`,
      suggestedFix: 'Reset manual_mip_bias to Default (0) unless intentionally overriding texture softness.',
    })
  }

  if (launch.mipBias != null && Number.isFinite(launch.mipBias) && launch.mipBias !== 0) {
    findings.push({
      id: 'launch-mip-bias-disables-road-fix',
      severity: 'warning',
      category: 'conflict',
      keys: ['mipBias', 'texture_sharpness'],
      summary: 'Numeric Texture LOD bias disables packaged road correction',
      explanation: `launch.mipBias (${launch.mipBias}) overrides the automatic upscaler bias, prevents the packaged road shader correction from activating, and may cause flickering or shimmering.`,
      suggestedFix: 'Reset Texture LOD bias to Default (auto) to remove the numeric override completely.',
    })
  }

  const upscaler = get('upscaler')
  const rr = get('ray_reconstruction')
  if (get('raw_reflections') === 'on' && (!['default', 'dlss'].includes(upscaler) || rr !== 'on')) {
    findings.push({
      id: 'raw-reflections-requires-dlss-rr',
      severity: 'error',
      category: 'conflict',
      keys: ['raw_reflections', 'upscaler', 'ray_reconstruction'],
      summary: 'Raw reflections requires DLSS and Ray Reconstruction',
      explanation: 'Raw reflections outputs unfiltered reflections that require DLSS Ray Reconstruction at startup.',
      suggestedFix: 'Turn Raw reflections Off or enable both DLSS and Ray Reconstruction before launching.',
    })
  }

  const fg = get('frame_generation')
  const fgActive = isActive(fg) && fg !== 'off'
  const fgGen = get('frame_generator')
  if (get('frame_warp') === 'on' && fgActive && ['fsr', 'xess'].includes(fgGen)) {
    findings.push({
      id: 'frame-warp-incompatible-fg',
      severity: 'warning',
      category: 'conflict',
      keys: ['frame_warp', 'frame_generator'],
      summary: 'Frame Warp cannot run with FSR or XeSS Frame Generation',
      explanation: 'Reflex 2 Frame Warp supports solo mode or DLSS Frame Generation only.',
      suggestedFix: 'Switch Frame generator to DLSS or turn Frame Warp Off.',
    })
  }

  if (get('taa') === '0' && ['dlss', 'fsr', 'xess'].includes(upscaler)) {
    findings.push({
      id: 'taa-zero-blocked-by-upscaler',
      severity: 'info',
      category: 'conflict',
      keys: ['taa', 'upscaler'],
      summary: 'Runtime protects TAA jitter while external upscaling is active',
      explanation: 'taa = 0 is ignored by the runtime while DLSS, FSR, or XeSS is requested to preserve temporal jitter.',
      suggestedFix: 'Reset taa to Default.',
    })
  }

  // 2. Unsupported hardware / provider options
  if (caps.vendor !== 'unknown' && !caps.supportsDlss) {
    if (upscaler === 'dlss') {
      findings.push({
        id: 'dlss-unsupported-vendor',
        severity: 'error',
        category: 'unsupported',
        keys: ['upscaler'],
        summary: 'DLSS requires an NVIDIA RTX GPU',
        explanation: `Detected GPU vendor (${caps.vendor}) does not support NVIDIA DLSS.`,
        suggestedFix: 'Select FSR or XeSS instead.',
      })
    }
    if (rr === 'on') {
      findings.push({
        id: 'rr-unsupported-vendor',
        severity: 'error',
        category: 'unsupported',
        keys: ['ray_reconstruction'],
        summary: 'Ray Reconstruction requires NVIDIA RTX hardware',
        explanation: `Detected GPU vendor (${caps.vendor}) cannot run nvngx_dlssd.dll.`,
        suggestedFix: 'Turn Ray Reconstruction Off.',
      })
    }
    if (isActive(get('reflex')) && get('reflex') !== 'off') {
      findings.push({
        id: 'reflex-unsupported-vendor',
        severity: 'warning',
        category: 'unsupported',
        keys: ['reflex'],
        summary: 'NVIDIA Reflex is unavailable on non-NVIDIA GPUs',
        explanation: 'The Reflex setting is ignored on AMD and Intel hardware.',
        suggestedFix: 'Reset Reflex to Default.',
      })
    }
  }

  if (fgActive && fgGen === 'fsr' && ['3x', '4x'].includes(fg)) {
    findings.push({
      id: 'fsr-fg-cap-2x',
      severity: 'warning',
      category: 'unsupported',
      keys: ['frame_generation', 'frame_generator'],
      summary: 'FSR Frame Generation is limited to 2x',
      explanation: `Requested ${fg} exceeds FSR's 2x cap.`,
      suggestedFix: 'Select 2x or switch to a supported multi-frame generator.',
    })
  }

  if (fgActive && fgGen === 'xess' && ['3x', '4x'].includes(fg) && caps.vendor !== 'unknown' && !caps.supportsXessMultiFg) {
    findings.push({
      id: 'xess-mfg-intel-only',
      severity: 'warning',
      category: 'unsupported',
      keys: ['frame_generation', 'frame_generator'],
      summary: 'XeSS 3x/4x Frame Generation requires Intel Arc',
      explanation: 'On NVIDIA and AMD GPUs, Intel XeSS Frame Generation runs at 2x.',
      suggestedFix: 'Set Frame generation to 2x.',
    })
  }

  // 3. No-reader & experimental overrides
  const activeNoReader = NO_READER_SETTING_KEYS.filter(key => isActive(get(key)))
  if (activeNoReader.length) {
    findings.push({
      id: 'no-confirmed-reader',
      severity: 'warning',
      category: 'no-reader',
      keys: [...activeNoReader],
      summary: 'Settings with no confirmed engine reader are active',
      explanation: `No engine reader was confirmed in crates/larp-game/src/settings.rs for: ${activeNoReader.join(', ')}. Do not rely on them for FPS or image quality.`,
      suggestedFix: 'Reset these keys to Default.',
    })
  }

  if (get('vrs_enabled') === 'on' || get('async_compute_enabled') === 'on') {
    const keys = (['vrs_enabled', 'async_compute_enabled'] as const).filter(k => get(k) === 'on')
    findings.push({
      id: 'legacy-experimental-flags',
      severity: 'warning',
      category: 'experimental',
      keys: [...keys],
      summary: 'Untested experimental rendering flags are enabled',
      explanation: `${keys.join(', ')} are marked Page::Untested and are no longer set by EXJIN v0.1.9+ presets.`,
      suggestedFix: 'Reset to Default unless deliberately benchmarking.',
    })
  }

  if (input.definitions) {
    const extraAdvanced: string[] = []
    for (const def of input.definitions) {
      if (def.advanced && isActive(get(def.key)) && !NO_READER_SETTING_KEYS.includes(def.key as typeof NO_READER_SETTING_KEYS[number])) {
        extraAdvanced.push(def.key)
      }
    }
    if (extraAdvanced.length) {
      findings.push({
        id: 'active-untested-overrides',
        severity: 'info',
        category: 'experimental',
        keys: extraAdvanced,
        summary: `${extraAdvanced.length} untested engine override(s) active`,
        explanation: 'Untested overrides may cause visual artifacts or instability depending on GPU and driver.',
      })
    }
  }

  // 4. Performance & visual risk hints
  if (caps.dedicatedVramGiB > 0 && caps.dedicatedVramGiB < 7.5) {
    if (get('texture_detail') === 'full' || get('texture_detail') === 'default') {
      findings.push({
        id: 'vram-full-textures-6gb',
        severity: 'warning',
        category: 'performance',
        keys: ['texture_detail'],
        summary: 'Full texture detail may pressure <= 6 GB VRAM',
        explanation: 'Consider 1 level down if VRAM alerts, soft distant textures, or stutters occur.',
      })
    }
    if (get('upscaler_mode') === 'native') {
      findings.push({
        id: 'native-upscaler-low-vram',
        severity: 'warning',
        category: 'performance',
        keys: ['upscaler_mode'],
        summary: 'Native upscaler mode increases VRAM and GPU load',
        explanation: 'Balanced or Performance typically offers more stable pacing on <= 6 GB GPUs.',
      })
    }
  }

  if (get('neural_rendering') === 'on' && ['2x', '3x'].includes(get('neural_rendering_passes')) && caps.dedicatedVramGiB > 0 && caps.dedicatedVramGiB <= 8.5) {
    findings.push({
      id: 'nr-multi-pass-clamped',
      severity: 'info',
      category: 'visual',
      keys: ['neural_rendering_passes'],
      summary: 'Multi-pass Neural Rendering clamps to 1x on <= 8 GB VRAM',
      explanation: 'The runtime caps Neural Rendering passes to 1x when dedicated or available VRAM is low.',
    })
  }

  // 4b. Visual, lighting & streaming override audit (keep Console Default clean unless intentionally overridden)
  const overrideAuditKeys = [
    'timecycle_quality',
    'global_illumination_quality',
    'texture_streaming_quality',
    'tree_quality',
    'lens_flares_screen_res_div_exponent',
    'gamma',
    'vignette',
  ] as const
  const activeVisualOverrides = overrideAuditKeys.filter(k => isActive(get(k)))
  if (activeVisualOverrides.length) {
    findings.push({
      id: 'visual-streaming-overrides-active',
      severity: 'info',
      category: 'visual',
      keys: [...activeVisualOverrides],
      summary: `Explicit visual/streaming override(s): ${activeVisualOverrides.join(', ')}`,
      explanation: 'These overrides replace the console default (timecycle_quality, global_illumination_quality, texture_streaming_quality, tree_quality, and lens_flares_screen_res_div_exponent are marked untested in settings.rs; lens_flares_screen_res_div_exponent is a flare resolution shift — MK 4fd5737 applies a dynamic floor 2..=3 keeping BrightPass <=270px at >1080p or with external upscalers, opt-out LARP_LENS_FLARES_ABOVE_RETAIL=1 — NOT bloom/glare intensity; no defect is asserted without evidence). Leave at Default to restore console-native behavior. Restart required where noted in Settings.',
    })
  }

  const distantTexKeys = [
    'tex_lod_scale_global',
    'tex_lod_scale_mat_high',
    'tex_lod_scale_mat_med',
    'tex_lod_scale_mat_low',
    'tex_lod_scale_buildings',
    'tex_lod_scale_objects',
    'tex_lod_scale_hd',
    'tex_lod_scale_orphan_hd',
    'tex_lod_scale_lod',
    'tex_lod_scale_slod1',
    'tex_lod_scale_slod2',
    'tex_lod_scale_slod3',
    'tex_lod_scale_slod4',
  ].filter(k => isActive(get(k)))
  if (distantTexKeys.length) {
    findings.push({
      id: 'distant-texture-lod-overrides',
      severity: 'warning',
      category: 'visual',
      keys: distantTexKeys,
      summary: `Manual distant-texture LOD override(s) active (${distantTexKeys.length})`,
      explanation: 'Manual tex_lod_scale_* values are marked untested in settings.rs and may cause softer or inconsistent distant rendering when set below console defaults. Reset to Default unless intentionally comparing distance scaling.',
      suggestedFix: 'Reset manual tex_lod_scale_* keys to Default.',
    })
  }

  // 4c. Frame pacing, FPS limiter & sync stack audit
  const frameRateRaw = get('frame_rate')
  const frameRateNum = /^\d+$/.test(frameRateRaw) ? Number(frameRateRaw) : null
  const framePacing = get('frame_pacing')
  const vsyncVal = get('vsync')
  const reflexVal = get('reflex')
  if (frameRateNum != null && frameRateNum > 0 && vsyncVal === 'on' && (reflexVal === 'on' || reflexVal === 'boost')) {
    findings.push({
      id: 'frame-limiter-sync-stack',
      severity: 'info',
      category: 'performance',
      keys: ['frame_rate', 'vsync', 'reflex'],
      summary: 'Multiple pacing/sync controls active together',
      explanation: `frame_rate (${frameRateNum}), vsync (on), and reflex (${reflexVal}) are all active. Combined limiters can interact unexpectedly; test with one primary cap if frame pacing fluctuates.`,
    })
  }
  if (frameRateNum != null && frameRateNum > 0 && framePacing === 'off') {
    findings.push({
      id: 'frame-pacing-off-with-cap',
      severity: 'info',
      category: 'performance',
      keys: ['frame_rate', 'frame_pacing'],
      summary: 'Smooth frame pacing is off with an active FPS cap',
      explanation: `With frame_rate=${frameRateNum} and frame_pacing=off, CPU-bound frames may alternate short/long intervals. Enable Smooth frame pacing (default) if pacing feels uneven.`,
    })
  }
  if (fgActive && frameRateNum != null && frameRateNum > 0 && frameRateNum <= 40) {
    findings.push({
      id: 'frame-rate-low-with-fg',
      severity: 'warning',
      category: 'performance',
      keys: ['frame_rate', 'frame_generation'],
      summary: 'Low FPS cap combined with Frame Generation',
      explanation: `A ${frameRateNum} FPS cap limits the native rate fed to Frame Generation, which can increase input latency and visual artifacts even when displayed FPS rises.`,
      suggestedFix: 'Raise or clear the FPS cap, or test with Frame Generation Off.',
    })
  }

  // 5. Accurate configuration readback (never claims matches=true without runtime ack)
  const readbackKeys: { key: string; source: ConfigReadbackEntry['source']; timing: TimingClass; saved: string }[] = [
    { key: 'console', source: 'launch.json', timing: 'next-launch', saved: launch.console ?? 'series-s' },
    { key: 'resolution', source: 'launch.json', timing: 'next-launch', saved: launch.resolution ?? 'default' },
    { key: 'upscaler', source: 'settings.ini', timing: 'frame-reset', saved: get('upscaler') },
    { key: 'upscaler_mode', source: 'settings.ini', timing: 'frame-reset', saved: get('upscaler_mode') },
    { key: 'texture_detail', source: 'settings.ini', timing: 'live', saved: get('texture_detail') },
    { key: 'texture_sharpness', source: 'settings.ini', timing: 'next-launch', saved: get('texture_sharpness') },
    { key: 'anisotropic_filtering', source: 'settings.ini', timing: 'next-launch', saved: get('anisotropic_filtering') },
    { key: 'draw_scale', source: 'settings.ini', timing: 'live', saved: get('draw_scale') },
    { key: 'crowd_density', source: 'settings.ini', timing: 'live', saved: get('crowd_density') },
    { key: 'traffic_density', source: 'settings.ini', timing: 'live', saved: get('traffic_density') },
    { key: 'frame_generation', source: 'settings.ini', timing: fgGen === 'xess' ? 'next-launch' : 'live', saved: fg },
    { key: 'frame_generator', source: 'settings.ini', timing: fgGen === 'xess' ? 'next-launch' : 'live', saved: fgGen },
    { key: 'frame_rate', source: 'settings.ini', timing: 'live', saved: get('frame_rate') },
    { key: 'frame_pacing', source: 'settings.ini', timing: 'live', saved: get('frame_pacing') },
    { key: 'lens_flares_screen_res_div_exponent', source: 'settings.ini', timing: 'live', saved: get('lens_flares_screen_res_div_exponent') },
    { key: 'rain_fix', source: 'settings.ini', timing: 'live', saved: get('rain_fix') },
  ]
  for (const key of INHERITED_QUALITY_KEYS) {
    // These controls have different per-setting application timings. Do not
    // invent a live guarantee without an authoritative runtime consumer.
    readbackKeys.push({ key, source: 'settings.ini', timing: 'unknown', saved: get(key) })
  }
  if (input.runtimePrefs) {
    const rp = input.runtimePrefs
    const envActive = (rp.weatherMode && rp.weatherMode !== 'dynamic')
      || (rp.timeMode && rp.timeMode !== 'auto')
      || !!rp.timeFreeze
    if (envActive && !launch.weatherFix) {
      findings.push({
        id: 'env-override-requires-weather-fix',
        severity: 'warning',
        category: 'conflict',
        keys: ['weather_fix', 'env_weather', 'env_time_mode', 'env_time_freeze'],
        summary: 'Weather/time override requires Weather fix (LARP_WEATHER_FIX=1)',
        explanation: 'apps/larp/src/environment.rs disables weather and time overrides unless LARP_WEATHER_FIX=1 is enabled so saves stay isolated.',
        suggestedFix: 'Enable Weather fix on Advanced Test Settings → Weather and time (or Game settings) before launching.',
      })
    }
    if (envActive) {
      findings.push({
        id: 'environment-visual-unverified',
        severity: 'warning',
        category: 'visual',
        keys: ['env_weather', 'env_time_mode', 'env_time_freeze'],
        summary: 'Environment requests do not establish visual effects',
        explanation: 'Acknowledgments can confirm a requested parameter but not visible rainfall, clouds, fog, sky lighting or a stationary world.',
        suggestedFix: 'Use Dynamic weather and Automatic time for a controlled performance baseline.',
      })
    }
    const savedWeather = values.env_weather
    if (isActive(savedWeather) && rp.weatherMode && savedWeather !== rp.weatherMode) {
      findings.push({
        id: 'weather-request-mismatch',
        severity: 'warning',
        category: 'conflict',
        keys: ['env_weather'],
        summary: 'Saved weather and launcher weather preference disagree',
        explanation: 'The settings file and launcher preference request different weather values. Only runtime acknowledgment can establish which request was accepted.',
        suggestedFix: 'Select the intended weather in the launcher and verify the runtime readback after restarting.',
      })
    }
    readbackKeys.push(
      { key: 'frame_pacing_mode', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.framePacingMode || 'default' },
      { key: 'stream_policy', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.streamPolicy || 'baseline' },
      { key: 'translation_mode', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.translationMode || 'inherit' },
      { key: 'pc_heap_mb', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.pcHeapMb || 'auto' },
      { key: 'adaptive_policy', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.adaptivePolicy || 'off' },
      { key: 'telemetry_enabled', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.telemetryEnabled ? 'on' : 'off' },
      { key: 'gpu_timestamps', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.gpuTimestamps === true ? 'on' : 'off' },
      { key: 'telemetry_window', source: 'exjin-prefs.json', timing: 'next-launch', saved: String(rp.telemetryWindow ?? 300) },
      { key: 'env_weather', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.weatherMode || 'dynamic' },
      { key: 'env_time_mode', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.timeMode || 'auto' },
      { key: 'env_time_hour', source: 'exjin-prefs.json', timing: 'next-launch', saved: formatCustomHour(rp.timeHour) },
      { key: 'env_time_freeze', source: 'exjin-prefs.json', timing: 'next-launch', saved: rp.timeFreeze ? 'on' : 'off' },
    )
  }

  const staleSession = !!(
    input.runtimeAckSessionId
    && input.activeSessionId
    && input.runtimeAckSessionId !== input.activeSessionId
  )
  const telemetryDisabled = input.telemetryActive === false
  const validStates = new Set([
    'received',
    'written',
    'applied',
    'effective',
    'pending_reset',
    'pending_restart',
    'unsupported',
  ])

  const readback: ConfigReadbackEntry[] = readbackKeys.map(item => {
    if (telemetryDisabled) {
      return {
        key: item.key,
        source: item.source,
        saved: item.saved,
        effective: 'unverified (telemetry disabled)',
        timing: item.timing,
        matches: false,
        note: 'EXJIN_TELEMETRY=0 suppresses runtime readback acknowledgments.',
      }
    }
    if (staleSession) {
      return {
        key: item.key,
        source: item.source,
        saved: item.saved,
        effective: 'unverified (stale session rejected)',
        timing: item.timing,
        matches: false,
        note: `Ignored ack from session ${input.runtimeAckSessionId} (active: ${input.activeSessionId}).`,
      }
    }
    const ack = runtimeAckFor(input.runtimeAck, item.key)
    if (ack && ack.value) {
      const stateRaw = ack.state.toLowerCase()
      const ackState = (validStates.has(stateRaw) ? stateRaw : 'unknown') as NonNullable<ConfigReadbackEntry['ackState']>
      const isConfirmed = ackState === 'effective' || ackState === 'applied'
      const matched = isConfirmed && runtimeValuesMatch(item.key, ack.value, item.saved)
      const note = ackState === 'written'
        ? 'Written to target; not yet proven visually effective.'
        : ackState === 'received'
          ? 'Received by runtime; awaiting write to consumer.'
          : ackState === 'pending_reset'
            ? 'Requires a renderer/frame reset to take effect.'
            : ackState === 'pending_restart'
              ? 'Requires restarting the game to take effect.'
              : ackState === 'unsupported'
                ? 'No active runtime consumer or build hook on this binary.'
                : ackState === 'unknown'
                  ? 'Unrecognized runtime acknowledgment state.'
                  : undefined
      return {
        key: item.key,
        source: item.source,
        saved: item.saved,
        effective: `${ack.value} [${ackState}]`,
        timing: item.timing,
        matches: matched,
        ackState,
        note: [note, inheritedQualityNote(item.key, item.saved)].filter(Boolean).join(' ') || undefined,
      }
    }
    const eff = runtimeEffective?.[item.key]
    const hasAck = eff !== undefined && eff !== '' && eff !== 'unobserved' && eff !== 'unknown'
    const effective = hasAck
      ? eff!
      : activeRun
        ? 'unknown (live run)'
        : 'unverified (awaiting runtime)'
    const matches = hasAck ? runtimeValuesMatch(item.key, eff!, item.saved) : false
    return {
      key: item.key,
      source: item.source,
      saved: item.saved,
      effective,
      timing: item.timing,
      matches,
      note: [!hasAck ? 'No runtime acknowledgment recorded for this setting.' : undefined,
        inheritedQualityNote(item.key, item.saved)].filter(Boolean).join(' ') || undefined,
    }
  })

  const counts: Record<ValidationSeverity, number> = { error: 0, warning: 0, info: 0 }
  for (const f of findings) counts[f.severity]++
  return { findings, readback, counts }
}
