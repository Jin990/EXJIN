// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Single authoritative typed schema, validation, and effective-state contract for
// EXJIN's dedicated Advanced Test Settings page.
//
// Design principles:
// - One validation and persistence source of truth per setting (no duplicates).
// - Strict runtime contract honesty verified against MK commit c7223dd75917c8eb2145962a3db64c71e4b88dae.
// - Never substitutes gamma, HDR brightness, or lens-flare resolution for intensity controls.
// - Preserves saved values across upgrades; defaults stay Safe / Off / Default / Auto / Baseline / Dynamic.

import { runtimeAckFor, runtimeValuesMatch } from './settings-readback'

export type AdvancedCategoryId =
  | 'frame_pacing'
  | 'rendering_streaming'
  | 'memory'
  | 'shaders_pipelines'
  | 'lighting_post'
  | 'weather_time'
  | 'experimental_runtime'

export type AdvancedLifecycle = 'live' | 'restart' | 'pending' | 'unsupported'
export type AdvancedStorageKind = 'prefs' | 'ini' | 'unsupported'
export type AdvancedControlKind = 'segmented' | 'switch' | 'select' | 'window-frames' | 'decimal-hour' | 'status-only'

export type SettingAckState =
  | 'received'
  | 'written'
  | 'applied'
  | 'effective'
  | 'pending_reset'
  | 'pending_restart'
  | 'unsupported'
  | 'unknown'

export interface SettingAckEntry {
  value: string
  state: SettingAckState | string
  raw?: string
}

export interface AdvancedOptionDef {
  value: string
  optionName: string
  explanation: string
  visualImpact: string
  perfImpact: string
  recommendedFor: string
  experimental?: boolean
}

export interface AdvancedSettingDef {
  id: string
  category: AdvancedCategoryId
  heading: string
  purpose: string
  storage: AdvancedStorageKind
  storageKey: string | null
  runtimeKey: string | null
  lifecycle: AdvancedLifecycle
  controlKind: AdvancedControlKind
  defaultValue: string
  visualImpact: string
  perfImpact: string
  recommendedUse: string
  compatibilityNote: string
  experimental?: boolean
  plannedValues?: string
  blockerNote?: string
  options: readonly AdvancedOptionDef[]
}

export interface AdvancedCategoryDef {
  id: AdvancedCategoryId
  heading: string
  summary: string
}

export interface ExjinRuntimePrefsShape {
  telemetryEnabled: boolean
  adaptivePolicy: 'off' | 'observe' | 'experimental' | string
  telemetryWindow: number
  translationMode?: 'inherit' | 'direct' | 'deferred' | 'auto' | string
  pcHeapMb?: 'auto' | '32' | '64' | '128' | string
  framePacingMode?: 'default' | 'balanced' | 'low_latency' | 'adaptive' | string
  streamPolicy?: 'baseline' | 'deadline' | string
  gpuTimestamps?: boolean
  weatherMode?: 'dynamic' | 'clear' | 'cloudy' | 'overcast' | 'rain' | 'storm' | 'fog' | string
  timeMode?: 'auto' | 'morning' | 'afternoon' | 'sunset' | 'night' | 'custom' | string
  timeHour?: number
  timeFreeze?: boolean
}

export interface TelemetryEffectiveHint {
  advisoryMode?: string | null
  policyMode?: string | null
  telemetryActive?: boolean | null
  buildFingerprint?: string | null
  sessionId?: string | null
  settingsAck?: Record<string, SettingAckEntry> | null
  settingsAckSeq?: number | null
  ackOutOfOrder?: boolean
  framePacingMode?: string | null
  framePacingEffective?: string | null
  flowOwner?: string | null
  flowDeadlineMs?: number | null
  flowSpikeActive?: boolean | null
  windowKind?: string | null
  phase?: string | null
  isStale?: boolean
  hasSession?: boolean
  windowCount?: number
}

export interface ControllerAuthoritySummary {
  controllerMode: 'off' | 'observe' | 'experimental'
  telemetryActive: boolean
  policyMode: 'off' | 'observe' | 'advisory'
  /** Kept for backward compatibility; always `false` under MK v0.1.15 independent authority. */
  coupledByPolicy: boolean
  explanation: string
}

/**
 * Mirrors MK v0.1.15 (`471c582`..`bb90bb6`) independent `EXJIN_MODE` / `EXJIN_TELEMETRY`
 * authority contract:
 * - `EXJIN_MODE=off|observe|experimental` controls policy authority directly.
 * - `EXJIN_TELEMETRY=0|1` controls telemetry & GPU timestamp emission independently.
 * - Launcher sessions always emit both explicitly and clear legacy `EXJIN_ADAPTIVE_POLICY`.
 */
export function resolveEffectiveControllerAuthority(
  prefs: Pick<ExjinRuntimePrefsShape, 'telemetryEnabled' | 'adaptivePolicy'>,
): ControllerAuthoritySummary {
  const ap = (prefs.adaptivePolicy || 'off').trim().toLowerCase()
  const tel = !!prefs.telemetryEnabled
  if (ap === 'experimental') {
    return {
      controllerMode: 'experimental',
      telemetryActive: tel,
      policyMode: 'advisory',
      coupledByPolicy: false,
      explanation: tel
        ? 'EXJIN_MODE=experimental and EXJIN_TELEMETRY=1 run bounded experimental policies with Pulse telemetry enabled.'
        : 'EXJIN_MODE=experimental runs background controllers while EXJIN_TELEMETRY=0 suppresses telemetry logs and GPU timestamps.',
    }
  }
  if (ap === 'observe' || ap === 'advisory') {
    return {
      controllerMode: 'observe',
      telemetryActive: tel,
      policyMode: 'observe',
      coupledByPolicy: false,
      explanation: tel
        ? 'EXJIN_MODE=observe and EXJIN_TELEMETRY=1 evaluate Pulse telemetry without mutating allocations.'
        : 'EXJIN_MODE=observe runs in observation mode while EXJIN_TELEMETRY=0 suppresses telemetry logs and GPU timestamps.',
    }
  }
  return {
    controllerMode: 'off',
    telemetryActive: tel,
    policyMode: 'off',
    coupledByPolicy: false,
    explanation: tel
      ? 'EXJIN_MODE=off keeps policy authority strictly Off while EXJIN_TELEMETRY=1 captures session telemetry independently.'
      : 'Both EXJIN_MODE=off and EXJIN_TELEMETRY=0 are set explicitly (legacy EXJIN_ADAPTIVE_POLICY cleared).',
  }
}

export const ADVANCED_CATEGORIES: readonly AdvancedCategoryDef[] = [
  {
    id: 'frame_pacing',
    heading: 'Frame pacing and latency',
    summary: 'Verified scheduling, smooth frame holding, and latency controls.',
  },
  {
    id: 'rendering_streaming',
    heading: 'Rendering and streaming',
    summary: 'Command-list translation and resolution-only rendering options.',
  },
  {
    id: 'memory',
    heading: 'VRAM and RAM management',
    summary: 'Host buffer heap sizing and adaptive resource policy modes.',
  },
  {
    id: 'shaders_pipelines',
    heading: 'Shader and pipeline management',
    summary: 'Pipeline cache status and safe cache inspection guidance.',
  },
  {
    id: 'lighting_post',
    heading: 'Lighting and post-processing',
    summary: 'Verified runtime intensity status (separate from gamma and HDR).',
  },
  {
    id: 'weather_time',
    heading: 'Weather and time',
    summary: 'World atmosphere and time-of-day override runtime status.',
  },
  {
    id: 'experimental_runtime',
    heading: 'Experimental runtime features',
    summary: 'Opt-in Pulse telemetry capture and sampling window configuration.',
  },
]

export const ADVANCED_SETTINGS_SCHEMA: readonly AdvancedSettingDef[] = [
  // 1. Frame pacing and latency
  {
    id: 'frame_pacing_mode',
    category: 'frame_pacing',
    heading: 'Frame Pacing Mode',
    purpose: 'Selects how EXJIN coordinates flip pacing, present gating, and swap-chain buffer hints.',
    storage: 'prefs',
    storageKey: 'framePacingMode',
    runtimeKey: 'EXJIN_FRAME_PACING_MODE',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'default',
    visualImpact: 'None. Never modifies graphics quality, shaders, or resolution.',
    perfImpact: 'Unknown on unmeasured scenes; Low Latency may trade smoothness for lower input delay.',
    recommendedUse: 'Keep Default unless troubleshooting uneven frame delivery or presentation wait spikes.',
    compatibilityNote: 'Default, Balanced and Adaptive yield optional presentation holds when an effective Frame Generation backend or active Reflex limiter owns pacing. The selected native FPS cap is unchanged.',
    options: [
      {
        value: 'default',
        optionName: 'Default',
        explanation: 'Uses baseline pacing for ordinary presentation and yields optional presentation holds to an effective Frame Generation backend or active Reflex limiter.',
        visualImpact: 'None.',
        perfImpact: 'Avoids an optional second-stage hold with active frame generation or an active Reflex limiter; performance benefit needs hardware validation.',
        recommendedFor: 'Daily gameplay and baseline benchmark comparisons.',
      },
      {
        value: 'balanced',
        optionName: 'Balanced',
        explanation: 'Uses flip pacing and present gating when Frame Generation is off; yields automatically to FG or Reflex limits.',
        visualImpact: 'None.',
        perfImpact: 'Aims for steadier frame intervals; exact delta depends on GPU/present load (Unknown until measured).',
        recommendedFor: '60 Hz / variable-refresh displays with FG disabled.',
      },
      {
        value: 'low_latency',
        optionName: 'Low Latency',
        explanation: 'Disables blocking-flip holding and hints 2 swap-chain buffers when Frame Generation is off and no external override applies.',
        visualImpact: 'None.',
        perfImpact: 'Lower queued-frame latency; may show slightly higher variance under GPU spikes.',
        recommendedFor: 'Input-sensitive testing without Frame Generation.',
      },
      {
        value: 'adaptive',
        optionName: 'Adaptive',
        explanation: 'Experimental mode that yields blocking-flip holding during Present- or GPU-bound windows using Pulse telemetry.',
        visualImpact: 'None.',
        perfImpact: 'Unknown until measured on matching steady-gameplay windows.',
        recommendedFor: 'Controlled A/B testing with Pulse telemetry enabled.',
        experimental: true,
      },
    ],
  },
  {
    id: 'frame_pacing',
    category: 'frame_pacing',
    heading: 'Smooth frame pacing',
    purpose: 'Controls runtime spacing of frames below the active FPS limit via settings.ini [picture].',
    storage: 'ini',
    storageKey: 'frame_pacing',
    runtimeKey: 'frame_pacing',
    lifecycle: 'live',
    controlKind: 'segmented',
    defaultValue: 'default',
    visualImpact: 'None. Affects frame presentation timing only.',
    perfImpact: 'Unknown exact delta; Off minimizes pacing delay but may alternate short and long frames.',
    recommendedUse: 'Use Default (On) for smooth delivery; test Off only when measuring presentation wait spikes.',
    compatibilityNote: 'If LARP_FRAME_PACING is set externally, the runtime locks this setting to the environment value.',
    options: [
      {
        value: 'default',
        optionName: 'Default',
        explanation: 'Clears the explicit override so the runtime default smooth pacer (On) stays active.',
        visualImpact: 'None.',
        perfImpact: 'Baseline runtime smooth pacing.',
        recommendedFor: 'Most systems and baseline comparisons.',
      },
      {
        value: 'on',
        optionName: 'On',
        explanation: 'Explicitly keeps frames evenly spaced below your active FPS cap.',
        visualImpact: 'None.',
        perfImpact: 'Reduces short/long frame alternation at the cost of slight pacing wait.',
        recommendedFor: 'Capped frame-rate targets.',
      },
      {
        value: 'off',
        optionName: 'Off',
        explanation: 'Disables smooth frame holding for lowest pacing delay.',
        visualImpact: 'None.',
        perfImpact: 'Lower pacing delay; higher risk of uneven frame spacing.',
        recommendedFor: 'Testing elevated presentation wait (present_ms) spikes.',
      },
    ],
  },

  // 2. Rendering and streaming
  {
    id: 'translation_mode',
    category: 'rendering_streaming',
    heading: 'Command-list translation',
    purpose: 'Selects Direct vs Deferred GPU command-list recording for controlled A/B runtime comparisons.',
    storage: 'prefs',
    storageKey: 'translationMode',
    runtimeKey: 'LARP_DEFER_LISTS',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'inherit',
    visualImpact: 'None expected when translation caches are valid.',
    perfImpact: 'Unknown across all CPUs; keep graphics settings identical when comparing modes.',
    recommendedUse: 'Keep Default (Inherit) for normal play; test Direct or Deferred only in matched A/B sessions.',
    compatibilityNote: 'Leaves external LARP_DEFER_LISTS environment overrides untouched when set to Inherit.',
    options: [
      {
        value: 'inherit',
        optionName: 'Original',
        explanation: 'Leaves LARP_DEFER_LISTS unset so the runtime default (and any external diagnostic override) applies.',
        visualImpact: 'None.',
        perfImpact: 'Baseline runtime default.',
        recommendedFor: 'Normal gameplay.',
      },
      {
        value: 'direct',
        optionName: 'Direct',
        explanation: 'Explicitly forces direct command-list translation (LARP_DEFER_LISTS=0).',
        visualImpact: 'None.',
        perfImpact: 'Reduces deferred worker overhead; may increase main-thread draw submission.',
        recommendedFor: 'Comparing against Deferred on matched workloads.',
      },
      {
        value: 'deferred',
        optionName: 'Deferred',
        explanation: 'Forces deferred command-list recording (LARP_DEFER_LISTS=1) for experimental testing.',
        visualImpact: 'None.',
        perfImpact: 'Shifts recording off the main thread; may trigger sleep/inline stalls on some systems.',
        recommendedFor: 'Experimental multi-core A/B benchmarking.',
        experimental: true,
      },
      {
        value: 'auto',
        optionName: 'Auto',
        explanation: 'Allows the runtime to select translation strategy automatically (LARP_DEFER_LISTS=auto).',
        visualImpact: 'None.',
        perfImpact: 'Unknown until measured on your hardware.',
        recommendedFor: 'Experimental comparison runs.',
        experimental: true,
      },
    ],
  },
  {
    id: 'stream_policy',
    category: 'rendering_streaming',
    heading: 'Streaming queue policy',
    purpose: 'Selects baseline DirectStorage scheduling or bounded deadline-escalation with 4:1 fairness for aged non-realtime reads.',
    storage: 'prefs',
    storageKey: 'streamPolicy',
    runtimeKey: 'EXJIN_STREAM_POLICY',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'baseline',
    visualImpact: 'None. Preserves graphics quality tiers, staging admission caps, and fence ownership.',
    perfImpact: 'Unknown exact delta across drives; Deadline aims to prevent background texture/mesh starvation under sustained realtime load.',
    recommendedUse: 'Keep Baseline for upstream parity; test Deadline on matched steady-gameplay captures when seeing late or missing resources.',
    compatibilityNote: 'Class 0 >=90 ms, class 1 >=45 ms, class 2 >=20 ms; class 3 realtime FIFO ring is never reordered. Applies on next game launch.',
    options: [
      {
        value: 'baseline',
        optionName: 'Baseline',
        explanation: 'Leaves EXJIN_STREAM_POLICY unset so exact upstream DirectStorage weighted round-robin scheduling runs.',
        visualImpact: 'None.',
        perfImpact: 'Baseline reference scheduling.',
        recommendedFor: 'Default gameplay and A/B baselines.',
      },
      {
        value: 'deadline',
        optionName: 'Deadline',
        explanation: 'Enables EXJIN_STREAM_POLICY=deadline with bounded age escalation and 4:1 fairness (MAX_RT_BEFORE_AGED=4) for waiting non-realtime reads.',
        visualImpact: 'None (may reduce late pop-in under heavy streaming — Unknown until measured on target storage).',
        perfImpact: 'Unknown until measured on matched drives and scenes.',
        recommendedFor: 'Opt-in A/B testing when streaming backlog or late resources rise.',
        experimental: true,
      },
    ],
  },
  {
    id: 'lens_flares_screen_res_div_exponent',
    category: 'rendering_streaming',
    heading: 'Lens flare resolution shift',
    purpose: 'Power-of-two resolution divisor for the lens-flare BrightPass buffer — NOT flare, bloom, or glare intensity.',
    storage: 'ini',
    storageKey: 'lens_flares_screen_res_div_exponent',
    runtimeKey: 'lens_flares_screen_res_div_exponent',
    lifecycle: 'live',
    controlKind: 'select',
    defaultValue: 'default',
    visualImpact: 'Changes flare buffer sharpness/size only; does not lower glare or bloom brightness.',
    perfImpact: 'Negligible on modern GPUs (Unknown exact delta).',
    recommendedUse: 'Keep Original (Default). Runtime dynamically floors to 2–4 at >1080p or with external upscalers.',
    compatibilityNote: 'Set LARP_LENS_FLARES_ABOVE_RETAIL=1 to opt out of the BrightPass <=270px clamp. Untested upstream key.',
    options: [
      { value: 'default', optionName: 'Original (Default)', explanation: 'Removes manual override so console default and dynamic BrightPass clamp (2–4) apply.', visualImpact: 'Original retail flare buffer scaling.', perfImpact: 'Baseline.', recommendedFor: 'Everyone.' },
      { value: '0', optionName: '0 (1/1x)', explanation: 'Full screen resolution unless clamped to 2–4 at >1080p or external upscaler.', visualImpact: 'Sharpest flares; may enlarge night starbursts if unclamped.', perfImpact: 'Slightly higher fill cost (Unknown exact delta).', recommendedFor: '1080p native inspection only.', experimental: true },
      { value: '1', optionName: '1 (1/2x)', explanation: 'Half resolution along each axis (subject to runtime dynamic floor 2–4).', visualImpact: 'Slightly softer flare buffer.', perfImpact: 'Unknown / minor.', recommendedFor: 'Testing only.' },
      { value: '2', optionName: '2 (1/4x)', explanation: 'Quarter resolution along each axis (matches 1080p and internally scaled 1440p clamp floor).', visualImpact: 'Balanced retail flare size.', perfImpact: 'Unknown / minor.', recommendedFor: '1080p–1440p baseline.' },
      { value: '3', optionName: '3 (1/8x)', explanation: 'Eighth resolution along each axis (matches 4K and externally upscaled 1440p clamp floor).', visualImpact: 'Compact flare buffer.', perfImpact: 'Unknown / minor.', recommendedFor: '4K or external upscalers.' },
      { value: '4', optionName: '4 (1/16x)', explanation: 'Sixteenth resolution along each axis.', visualImpact: 'Softest / smallest flare pass.', perfImpact: 'Lowest fill cost (Unknown exact delta).', recommendedFor: 'Diagnostic comparison only.' },
    ],
  },

  // 3. VRAM and RAM management
  {
    id: 'pc_heap_mb',
    category: 'memory',
    heading: 'PC Buffer Heap',
    purpose: 'Sets an explicit host-visible PC buffer heap size (EXJIN_PC_HEAP_MB) or lets adaptive sizing run automatically.',
    storage: 'prefs',
    storageKey: 'pcHeapMb',
    runtimeKey: 'EXJIN_PC_HEAP_MB',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'auto',
    visualImpact: 'None.',
    perfImpact: 'Trades host commit footprint against transient buffer allocation churn (Unknown exact FPS delta).',
    recommendedUse: 'Keep Auto unless diagnosing tight 16 GB system RAM/commit pressure.',
    compatibilityNote: 'In Experimental EXJIN_MODE with Auto, the runtime may reduce ReadBack/Shared heaps.',
    options: [
      { value: 'auto', optionName: 'Auto', explanation: 'Leaves EXJIN_PC_HEAP_MB unset so the runtime chooses default adaptive heap sizing.', visualImpact: 'None.', perfImpact: 'Baseline memory behavior.', recommendedFor: 'All systems by default.' },
      { value: '32', optionName: '32 MiB', explanation: 'Caps host buffer heap to 32 MiB for lowest commit overhead.', visualImpact: 'None.', perfImpact: 'Lowest host commit footprint; may increase reuse churn.', recommendedFor: '16 GB RAM systems experiencing critical commit pressure.' },
      { value: '64', optionName: '64 MiB', explanation: 'Fixes host buffer heap at 64 MiB.', visualImpact: 'None.', perfImpact: 'Balanced host commit vs allocation reuse.', recommendedFor: 'Mid-range testing.' },
      { value: '128', optionName: '128 MiB', explanation: 'Sets a larger 128 MiB host buffer heap for generous headroom.', visualImpact: 'None.', perfImpact: 'Higher commit usage; fewer heap splits.', recommendedFor: '32 GB+ RAM diagnostic runs.' },
    ],
  },
  {
    id: 'adaptive_policy',
    category: 'memory',
    heading: 'Adaptive runtime policy',
    purpose: 'Controls EXJIN_MODE scheduling, memory observation, and bounded experimental reserve/heap policies.',
    storage: 'prefs',
    storageKey: 'adaptivePolicy',
    runtimeKey: 'EXJIN_MODE',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'off',
    visualImpact: 'None in Off/Observe. Experimental never lowers graphics presets silently.',
    perfImpact: 'Off/Observe add minimal async Pulse overhead when enabled; Experimental delta is Unknown until measured.',
    recommendedUse: 'Use Observe for diagnostics and profiling; enable Experimental only for controlled testing.',
    compatibilityNote: 'MK 890ba02 feeds true DXGI adapter-wide VRAM into MemoryPolicyController and ResourceBudgetCoordinator.',
    options: [
      { value: 'off', optionName: 'Off', explanation: 'Safe default. Disables EXJIN adaptive policy adjustments and leaves baseline allocation untouched.', visualImpact: 'None.', perfImpact: 'Zero policy overhead.', recommendedFor: 'Default stable gameplay.' },
      { value: 'observe', optionName: 'Observe', explanation: 'Observation-only diagnostic mode. Evaluates and logs Pulse, reserve, and memory signals without mutating allocations.', visualImpact: 'None.', perfImpact: 'Minimal async logging overhead.', recommendedFor: 'Collecting clean diagnostic baselines.' },
      { value: 'experimental', optionName: 'Experimental', explanation: 'Enables bounded adaptive FG reserve caps, tighten-only upload spares, speculative preload/stream gates, and non-blocking idle read-pool trimming.', visualImpact: 'None.', perfImpact: 'Unknown until measured on matched steady-gameplay sessions.', recommendedFor: 'Opt-in testing on constrained VRAM/RAM hardware.', experimental: true },
    ],
  },

  // 4. Shader and pipeline management (honest status, no destructive toggles or duplicates)
  {
    id: 'shader_cache_policy',
    category: 'shaders_pipelines',
    heading: 'Shader & pipeline cache protection',
    purpose: 'Preserves v0.7.2-compatible shader and pipeline caches automatically across updates and launches.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'protected',
    visualImpact: 'None.',
    perfImpact: 'Avoids unnecessary cold shader recompilation stalls.',
    recommendedUse: 'Manage selective cleanup strictly from EXJIN Control Center → Caches (never automatic).',
    compatibilityNote: 'MK bb90bb6 leaves all v0.7.2 pinned shader and pipeline cache inputs completely unchanged.',
    plannedValues: 'Protected (always on)',
    blockerNote: 'Runtime shader preparation mode and lazy pipeline flags remain in Game / Play settings to avoid duplicate conflicting controls.',
    options: [],
  },

  // 5. Lighting and post-processing (honest status — verified absent in bb90bb6 / postfx.rs)
  {
    id: 'bloom_intensity',
    category: 'lighting_post',
    heading: 'Bloom',
    purpose: 'Controls bright-surface bloom glow intensity without altering scene gamma or HDR brightness.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Low / Medium / Original).',
    perfImpact: 'Unknown — no runtime consumer exists yet.',
    recommendedUse: 'Original appearance is preserved by default until a verified bloom shader hook exists.',
    compatibilityNote: 'Never substituted with gamma, HDR brightness, or lens-flare resolution shift.',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Verified absent in bb90bb6: crates/larp-shader/src/emit/postfx.rs contains only boolean strips for vignette, dark_edges, dof, and heat_haze.',
    options: [],
  },
  {
    id: 'glare_intensity',
    category: 'lighting_post',
    heading: 'Glare',
    purpose: 'Controls light glare intensity from headlights, sun reflections, and bright emissives.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Low / Medium / Original).',
    perfImpact: 'Unknown — no runtime consumer exists yet.',
    recommendedUse: 'Original appearance is preserved until verified runtime support ships.',
    compatibilityNote: 'Never substituted with gamma or HDR brightness.',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Verified absent in bb90bb6: no glare constant-buffer offset or GFX10 shader IR hook exists in crates/.',
    options: [],
  },
  {
    id: 'light_scattering_intensity',
    category: 'lighting_post',
    heading: 'Light scattering',
    purpose: 'Controls atmospheric light scattering intensity independently from exposure and gamma.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Low / Medium / Original).',
    perfImpact: 'Unknown — no runtime consumer exists yet.',
    recommendedUse: 'Original appearance is preserved by default.',
    compatibilityNote: 'Distinct from subsurface_scatter_quality (skin scattering) and heat_haze (boolean skip).',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Verified absent in bb90bb6: CS_*ApplyDiffusionInScattering_HeatHaze only supports a boolean heat-haze skip keeping atmospheric scattering intact.',
    options: [],
  },
  {
    id: 'lens_flare_intensity',
    category: 'lighting_post',
    heading: 'Lens flare intensity',
    purpose: 'Controls lens flare brightness/opacity strictly separately from lens-flare buffer resolution.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Low / Medium / Original).',
    perfImpact: 'Unknown — no runtime consumer exists yet.',
    recommendedUse: 'Original appearance is preserved; resolution divisor lives under Rendering and streaming.',
    compatibilityNote: 'Do not confuse with lens_flares_screen_res_div_exponent (buffer resolution shift only).',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Verified absent in c7223dd: only lens_flares_screen_res_div_exponent (0x568, resolution divisor) exists. Optional variant contract ready in lighting_variant.rs.',
    options: [],
  },
  {
    id: 'volumetric_fog_intensity',
    category: 'lighting_post',
    heading: 'Volumetric fog intensity',
    purpose: 'Controls volumetric fog density/intensity strictly separately from volumetrics_quality tier.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending Windows DXC/dxil-validated shader variant (planned: Low / Medium / Original).',
    perfImpact: 'Unknown — no verified shader variant active yet.',
    recommendedUse: 'Original appearance is preserved by default.',
    compatibilityNote: 'Distinct from volumetrics_quality (quality tier). Optional variant contract ready in lighting_variant.rs.',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Awaiting Windows DXC/dxil validation via scripts/validate-exjin-lighting-shaders.ps1.',
    options: [],
  },

  // 6. Weather and time (verified v0.1.15 environment.rs controls — build 1.0.2.1 + LARP_WEATHER_FIX=1)
  {
    id: 'env_weather',
    category: 'weather_time',
    heading: 'Weather override',
    purpose: 'Startup weather default for build 1.0.2.1 (live in-game changes use F10 → Weather override, never env vars).',
    storage: 'prefs',
    storageKey: 'weatherMode',
    runtimeKey: 'EXJIN_WEATHER',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'dynamic',
    visualImpact: 'Overrides ambient world weather outside missions and cutscenes; Dynamic restores the original schedule.',
    perfImpact: 'Unknown exact delta; Rain/Storm/Fog may increase volumetric/particle load depending on scene.',
    recommendedUse: 'Keep Dynamic for normal play; requires Weather fix (LARP_WEATHER_FIX=1) so saves stay isolated.',
    compatibilityNote: 'Build 1.0.2.1 only with LARP_WEATHER_FIX=1. Missing weather categories report Unsupported honestly.',
    options: [
      { value: 'dynamic', optionName: 'Dynamic', explanation: 'Original dynamic weather schedule (zero memory writes or locks on weather ticks).', visualImpact: 'Original.', perfImpact: 'Baseline.', recommendedFor: 'Normal gameplay and save safety.' },
      { value: 'clear', optionName: 'Clear', explanation: 'Discovers sunny/extrasunny/clear from the live loaded weather table via joaat hashes.', visualImpact: 'Clear skies.', perfImpact: 'Baseline/low.', recommendedFor: 'Testing sunset/glare and baselines.' },
      { value: 'cloudy', optionName: 'Cloudy', explanation: 'Discovers cloudy/clouds/partlycloudy from the live loaded weather table.', visualImpact: 'Cloud cover.', perfImpact: 'Unknown.', recommendedFor: 'Visual comparison runs.' },
      { value: 'overcast', optionName: 'Overcast', explanation: 'Discovers overcast from the live loaded weather table.', visualImpact: 'Diffused sky lighting.', perfImpact: 'Unknown.', recommendedFor: 'Visual comparison runs.' },
      { value: 'rain', optionName: 'Rain', explanation: 'Discovers rain/shower/drizzle from the live loaded weather table.', visualImpact: 'Rainfall effects.', perfImpact: 'May increase GPU particle/wet-surface cost.', recommendedFor: 'Rain Fix / particle diagnostics.' },
      { value: 'storm', optionName: 'Storm', explanation: 'Discovers thunderstorm/tropicalstorm/hurricane from the live loaded weather table.', visualImpact: 'Heavy storm weather.', perfImpact: 'Higher particle/lighting cost.', recommendedFor: 'Storm diagnostics.' },
      { value: 'fog', optionName: 'Fog', explanation: 'Discovers fog/foggy/mist/haze from the live loaded weather table (Unsupported if absent).', visualImpact: 'Dense atmospheric fog.', perfImpact: 'Unknown.', recommendedFor: 'Fog/scattering diagnostics.' },
    ],
  },
  {
    id: 'env_time_mode',
    category: 'weather_time',
    heading: 'Time of day',
    purpose: 'Startup time-of-day shift via time_offset without pausing mission timers (live changes via F10).',
    storage: 'prefs',
    storageKey: 'timeMode',
    runtimeKey: 'EXJIN_TIME',
    lifecycle: 'restart',
    controlKind: 'segmented',
    defaultValue: 'auto',
    visualImpact: 'Shifts sun/sky hour outside missions and cutscenes; Auto restores original game clock.',
    perfImpact: 'None direct (lighting cost varies naturally between day and night scenes).',
    recommendedUse: 'Requires build 1.0.2.1 + Weather fix (LARP_WEATHER_FIX=1). Written ack requires Windows visual verification.',
    compatibilityNote: 'Restores original time_offset before saves and yields during story missions/cutscenes.',
    options: [
      { value: 'auto', optionName: 'Automatic', explanation: 'Original dynamic time progression (zero writes).', visualImpact: 'Original.', perfImpact: 'Baseline.', recommendedFor: 'Normal gameplay.' },
      { value: 'morning', optionName: 'Morning', explanation: 'Shifts toward 08:00.', visualImpact: 'Low morning sun.', perfImpact: 'Unknown.', recommendedFor: 'Scattering/shadow diagnostics.' },
      { value: 'afternoon', optionName: 'Afternoon', explanation: 'Shifts toward 14:00.', visualImpact: 'High daylight.', perfImpact: 'Unknown.', recommendedFor: 'Road/LOD baselines.' },
      { value: 'sunset', optionName: 'Sunset', explanation: 'Shifts toward 18:30.', visualImpact: 'Golden hour / low sun.', perfImpact: 'Unknown.', recommendedFor: 'Sunset brightness diagnostics.' },
      { value: 'night', optionName: 'Night', explanation: 'Shifts toward 22:30.', visualImpact: 'Night lighting / headlights.', perfImpact: 'Unknown.', recommendedFor: 'Headlight glare diagnostics.' },
      { value: 'custom', optionName: 'Custom', explanation: 'Uses the Custom hour setting (0–23.99).', visualImpact: 'Target hour.', perfImpact: 'Unknown.', recommendedFor: 'Exact repeatable captures.' },
    ],
  },
  {
    id: 'env_time_hour',
    category: 'weather_time',
    heading: 'Custom time hour',
    purpose: 'Requested 24-hour lighting clock value (decimal hours, e.g. 18.5 = 18:30), used when Time of day is Custom.',
    storage: 'prefs',
    storageKey: 'timeHour',
    runtimeKey: 'EXJIN_TIME_HOUR',
    lifecycle: 'restart',
    controlKind: 'decimal-hour',
    defaultValue: '12',
    visualImpact: 'Sets target sun angle when Time of day is Custom.',
    perfImpact: 'None direct.',
    recommendedUse: 'Only active when Time of day is set to Custom.',
    compatibilityNote: 'Clamped to [0.0, 23.999].',
    options: [
      { value: '0', optionName: '00:00 (Midnight)', explanation: 'Midnight.', visualImpact: 'Night.', perfImpact: 'Unknown.', recommendedFor: 'Night captures.' },
      { value: '6', optionName: '06:00 (Dawn)', explanation: 'Dawn.', visualImpact: 'Low sun.', perfImpact: 'Unknown.', recommendedFor: 'Dawn captures.' },
      { value: '8', optionName: '08:00 (Morning)', explanation: 'Morning.', visualImpact: 'Morning sun.', perfImpact: 'Unknown.', recommendedFor: 'Morning captures.' },
      { value: '12', optionName: '12:00 (Noon)', explanation: 'Noon (default custom hour).', visualImpact: 'Overhead sun.', perfImpact: 'Unknown.', recommendedFor: 'Daylight baselines.' },
      { value: '14', optionName: '14:00 (Afternoon)', explanation: 'Afternoon.', visualImpact: 'Bright daylight.', perfImpact: 'Unknown.', recommendedFor: 'Afternoon captures.' },
      { value: '18', optionName: '18:00 (Sunset)', explanation: 'Early sunset.', visualImpact: 'Golden hour.', perfImpact: 'Unknown.', recommendedFor: 'Glare/sunset checks.' },
      { value: '20', optionName: '20:00 (Dusk)', explanation: 'Dusk.', visualImpact: 'Twilight.', perfImpact: 'Unknown.', recommendedFor: 'Dusk captures.' },
      { value: '22', optionName: '22:00 (Night)', explanation: 'Night.', visualImpact: 'Night lighting.', perfImpact: 'Unknown.', recommendedFor: 'Headlight checks.' },
    ],
  },
  {
    id: 'env_time_freeze',
    category: 'weather_time',
    heading: 'Hold lighting clock (experimental)',
    purpose: 'Requests a fixed lighting clock only. Does not freeze traffic, pedestrians, physics, player movement, or mission timers.',
    storage: 'prefs',
    storageKey: 'timeFreeze',
    runtimeKey: 'EXJIN_TIME_FREEZE',
    lifecycle: 'restart',
    controlKind: 'switch',
    defaultValue: 'off',
    visualImpact: 'Intended to hold the lighting clock; actual scene lighting needs visual verification.',
    perfImpact: 'None.',
    recommendedUse: 'Keep Off for normal gameplay. Enable only for visual verification; this is not a world-freeze control.',
    compatibilityNote: 'Requires build 1.0.2.1 + LARP_WEATHER_FIX=1. Live toggle available in F10.',
    options: [
      { value: 'off', optionName: 'Off', explanation: 'Clock advances normally.', visualImpact: 'Dynamic.', perfImpact: 'None.', recommendedFor: 'Daily play.' },
      { value: 'on', optionName: 'On', explanation: 'Continuously holds time_offset to keep the sun angle steady.', visualImpact: 'Static lighting.', perfImpact: 'None.', recommendedFor: 'Matched visual benchmarks.' },
    ],
  },

  // 7. Experimental runtime features
  {
    id: 'telemetry_enabled',
    category: 'experimental_runtime',
    heading: 'EXJIN Pulse telemetry',
    purpose: 'Enables asynchronous EXJIN_TELEMETRY=1 session window logging independently of EXJIN_MODE.',
    storage: 'prefs',
    storageKey: 'telemetryEnabled',
    runtimeKey: 'EXJIN_TELEMETRY',
    lifecycle: 'restart',
    controlKind: 'switch',
    defaultValue: 'off',
    visualImpact: 'None.',
    perfImpact: 'Very low async overhead (measured in microseconds per window via pulse_overhead_us).',
    recommendedUse: 'Turn On when capturing diagnostics, diagnosing stutters, or running A/B tests.',
    compatibilityNote: 'Strictly independent of EXJIN_MODE in MK v0.1.15 (471c582..bb90bb6): launcher explicitly sets EXJIN_TELEMETRY=0 or 1.',
    options: [
      { value: 'off', optionName: 'Off', explanation: 'Sets EXJIN_TELEMETRY=0 explicitly, suppressing telemetry logs and GPU timestamps even when EXJIN_MODE is Observe or Experimental.', visualImpact: 'None.', perfImpact: 'Zero telemetry logging overhead.', recommendedFor: 'Daily gameplay when diagnostics are not needed.' },
      { value: 'on', optionName: 'On', explanation: 'Sets EXJIN_TELEMETRY=1 explicitly so Pulse emits DXGI VRAM, XeSS PresentStatus, settings_ack, and frame-time window logs even when EXJIN_MODE=off.', visualImpact: 'None.', perfImpact: 'Minimal async overhead (reported as pulse_overhead_us).', recommendedFor: 'Diagnostics, Control Center charts, and Hardware Advisor evidence.' },
    ],
  },
  {
    id: 'gpu_timestamps',
    category: 'experimental_runtime',
    heading: 'GPU execution timestamps',
    purpose: 'Controls EXJIN_GPU_TIMESTAMPS=1|0 for approximate command-list GPU span timing when telemetry is active.',
    storage: 'prefs',
    storageKey: 'gpuTimestamps',
    runtimeKey: 'EXJIN_GPU_TIMESTAMPS',
    lifecycle: 'restart',
    controlKind: 'switch',
    defaultValue: 'off',
    visualImpact: 'None.',
    perfImpact: 'Zero-wait query-heap reads when telemetry is active; automatically forced off (EXJIN_GPU_TIMESTAMPS=0) when EXJIN_TELEMETRY=0.',
    recommendedUse: 'Off by default for ordinary play and frame-time benchmarks. Enable only for focused GPU profiling; Pulse frame, VRAM and RAM telemetry remains available with timestamps Off.',
    compatibilityNote: 'List-level approximate spans only (gpu_exec_mode=list_span_approx), never per-pass timers.',
    options: [
      { value: 'off', optionName: 'Off', explanation: 'Sets EXJIN_GPU_TIMESTAMPS=0 explicitly so no command-list GPU timestamp queries are emitted.', visualImpact: 'None.', perfImpact: 'Zero GPU timestamp overhead.', recommendedFor: 'Lower-overhead captures or troubleshooting timestamp drops.' },
      { value: 'on', optionName: 'On', explanation: 'Sets EXJIN_GPU_TIMESTAMPS=1 when EXJIN_TELEMETRY=1 so Pulse records approximate graphics/compute execution spans.', visualImpact: 'None.', perfImpact: 'Asynchronous query overhead varies by workload; compare with timestamps Off if needed.', recommendedFor: 'GPU bottleneck and coverage diagnostics.' },
    ],
  },
  {
    id: 'telemetry_window',
    category: 'experimental_runtime',
    heading: 'Diagnostic report interval (frames)',
    purpose: 'Number of rendered frames per Pulse telemetry summary window (30–3600 frames — NOT seconds).',
    storage: 'prefs',
    storageKey: 'telemetryWindow',
    runtimeKey: 'EXJIN_TELEMETRY_WINDOW',
    lifecycle: 'restart',
    controlKind: 'window-frames',
    defaultValue: '300',
    visualImpact: 'None.',
    perfImpact: 'Larger windows reduce log frequency and smooth percentile noise; tiny windows (<60) are flagged low-sample.',
    recommendedUse: 'Keep 300 frames (~10s at 30 FPS) for steady diagnostics; use 600–1200 for longer benchmark runs.',
    compatibilityNote: 'Measured strictly in rendered frames, never seconds. Clamped to 30–3600.',
    options: [
      { value: '120', optionName: '120', explanation: 'Shorter 120-frame window for faster feedback during quick checks.', visualImpact: 'None.', perfImpact: 'Slightly more frequent log writes.', recommendedFor: 'Quick smoke tests.' },
      { value: '300', optionName: '300 (Default)', explanation: 'Balanced 300-frame disjoint summary window (~5s at 60 FPS, ~10s at 30 FPS).', visualImpact: 'None.', perfImpact: 'Negligible.', recommendedFor: 'Standard diagnostics and Control Center.' },
      { value: '600', optionName: '600', explanation: 'Longer 600-frame window for smoother 1% / 0.1% lows.', visualImpact: 'None.', perfImpact: 'Minimal.', recommendedFor: 'Steady gameplay comparisons.' },
      { value: '1200', optionName: '1200', explanation: 'Extended 1200-frame window for thorough reproducible benchmarks.', visualImpact: 'None.', perfImpact: 'Minimal.', recommendedFor: 'Full matched A/B benchmark runs.' },
    ],
  },
]

export function getAdvancedSetting(id: string): AdvancedSettingDef | undefined {
  return ADVANCED_SETTINGS_SCHEMA.find(s => s.id === id)
}

export function resolveRequestedValue(
  setting: AdvancedSettingDef,
  prefs: ExjinRuntimePrefsShape,
  values: Readonly<Record<string, string | undefined>>,
): string {
  if (setting.storage === 'unsupported') return setting.defaultValue
  if (setting.storage === 'ini' && setting.storageKey) {
    const v = values[setting.storageKey]
    return v && v !== '' ? v : setting.defaultValue
  }
  switch (setting.id) {
    case 'telemetry_enabled': return prefs.telemetryEnabled ? 'on' : 'off'
    case 'gpu_timestamps': return prefs.gpuTimestamps === true ? 'on' : 'off'
    case 'adaptive_policy': return prefs.adaptivePolicy || 'off'
    case 'telemetry_window': return String(clampTelemetryWindow(prefs.telemetryWindow))
    case 'translation_mode': return prefs.translationMode || 'inherit'
    case 'pc_heap_mb': return prefs.pcHeapMb || 'auto'
    case 'frame_pacing_mode': return prefs.framePacingMode || 'default'
    case 'stream_policy': return prefs.streamPolicy || 'baseline'
    case 'env_weather': return prefs.weatherMode || 'dynamic'
    case 'env_time_mode': return prefs.timeMode || 'auto'
    case 'env_time_hour': return formatCustomHour(prefs.timeHour)
    case 'env_time_freeze': return prefs.timeFreeze ? 'on' : 'off'
    default: return setting.defaultValue
  }
}

export function resolveEffectiveValue(
  setting: AdvancedSettingDef,
  requested: string,
  telemetry: TelemetryEffectiveHint | null | undefined,
  prefs?: Pick<ExjinRuntimePrefsShape, 'telemetryEnabled' | 'adaptivePolicy'>,
): { text: string; provenance: 'unobserved' | 'historical' | 'measured' | 'pending' | 'unsupported'; pendingRestart?: boolean; ackState?: SettingAckState } {
  if (setting.storage === 'unsupported') {
    return { text: 'Unavailable (no runtime consumer)', provenance: 'unsupported' }
  }
  const hasSession = !!telemetry && (telemetry.hasSession ?? ((telemetry.windowCount ?? 1) > 0))
  const authority = prefs ? resolveEffectiveControllerAuthority(prefs) : null
  if (telemetry && telemetry.telemetryActive === false) {
    return {
      text: 'Telemetry disabled (no runtime readback)',
      provenance: 'unobserved',
    }
  }
  if (!telemetry || !hasSession) {
    if (setting.id === 'gpu_timestamps' && authority && !authority.telemetryActive) {
      return {
        text: 'Off while EXJIN_TELEMETRY=0',
        provenance: 'pending',
      }
    }
    return {
      text: setting.lifecycle === 'live'
        ? `Saved (${requested}) — awaiting runtime ack`
        : 'Unobserved (awaiting next session)',
      provenance: setting.lifecycle === 'live' ? 'pending' : 'unobserved',
    }
  }
  const hist = !!telemetry.isStale
  const ack = !hist && !telemetry.ackOutOfOrder ? runtimeAckFor(telemetry.settingsAck, setting.id) : undefined
  if (ack && ack.value) {
    const state = ack.state.toLowerCase()
    const mismatch = !runtimeValuesMatch(setting.id, ack.value, requested)
    switch (state) {
      case 'effective':
        return {
          text: `${ack.value} (effective)`,
          provenance: mismatch ? 'pending' : 'measured',
          pendingRestart: mismatch && setting.lifecycle === 'restart',
          ackState: 'effective',
        }
      case 'applied':
        return {
          text: `${ack.value} (applied${mismatch && setting.lifecycle === 'restart' ? ` · pending restart` : ''})`,
          provenance: mismatch ? 'pending' : 'measured',
          pendingRestart: mismatch && setting.lifecycle === 'restart',
          ackState: 'applied',
        }
      case 'written':
        return {
          text: `${ack.value} (written — not proven visually effective)`,
          provenance: 'pending',
          ackState: 'written',
        }
      case 'received':
        return {
          text: `${ack.value} (received — awaiting write)`,
          provenance: 'pending',
          ackState: 'received',
        }
      case 'pending_reset':
        return {
          text: `${ack.value} (pending frame reset)`,
          provenance: 'pending',
          ackState: 'pending_reset',
        }
      case 'pending_restart':
        return {
          text: `${ack.value} (pending restart)`,
          provenance: 'pending',
          pendingRestart: true,
          ackState: 'pending_restart',
        }
      case 'unsupported':
        return {
          text: `${ack.value} (unsupported on this build)`,
          provenance: 'unsupported',
          ackState: 'unsupported',
        }
      default:
        return {
          text: `${ack.value} (unrecognized ack state)`,
          provenance: 'unobserved',
          ackState: 'unknown',
        }
    }
  }
  if (setting.id === 'frame_pacing_mode') {
    const eff = telemetry.framePacingEffective
    const obsMode = telemetry.framePacingMode
    const modeMismatch = !hist && !!obsMode && obsMode !== requested
    if (!eff || eff === 'unobserved' || eff === 'unknown') {
      return {
        text: 'Unobserved (awaiting FLIP)',
        provenance: 'unobserved',
        pendingRestart: modeMismatch,
      }
    }
    const flowSuffix = telemetry.flowOwner && telemetry.flowOwner !== 'unknown'
      ? ` · owner: ${telemetry.flowOwner}${telemetry.flowSpikeActive === true ? ' (spike)' : ''}`
      : ''
    const restartSuffix = modeMismatch ? ` · pending restart (last: ${obsMode})` : ''
    return {
      text: `${eff}${flowSuffix}${restartSuffix}`,
      provenance: hist ? 'historical' : modeMismatch ? 'pending' : 'measured',
      pendingRestart: modeMismatch,
    }
  }
  if (setting.id === 'adaptive_policy') {
    const obsMode = telemetry.advisoryMode
    if (!obsMode) return { text: 'Unobserved', provenance: 'unobserved' }
    const expectedMode = authority ? authority.controllerMode : requested
    const modeMismatch = !hist && obsMode !== expectedMode
    return {
      text: modeMismatch ? `${obsMode} · pending restart (next: ${expectedMode})` : obsMode,
      provenance: hist ? 'historical' : modeMismatch ? 'pending' : 'measured',
      pendingRestart: modeMismatch,
    }
  }
  if (setting.id === 'telemetry_enabled') {
    if (requested === 'off') {
      return {
        text: hist ? 'Seen in prior session (requested off)' : 'Active in latest session · restart pending (off)',
        provenance: hist ? 'historical' : 'pending',
        pendingRestart: !hist,
      }
    }
    return {
      text: hist ? 'Seen in prior session' : 'Observed in latest session',
      provenance: hist ? 'historical' : 'measured',
    }
  }
  if (setting.id === 'gpu_timestamps' && authority && !authority.telemetryActive) {
    return {
      text: 'Off while EXJIN_TELEMETRY=0',
      provenance: 'pending',
    }
  }
  return {
    text: setting.lifecycle === 'live'
      ? `Saved (${requested}) — awaiting runtime ack`
      : 'Unobserved (next launch)',
    provenance: setting.lifecycle === 'live' ? 'pending' : 'unobserved',
  }
}

export function clampTelemetryWindow(raw: unknown): number {
  const n = Math.round(Number(raw))
  if (!Number.isFinite(n)) return 300
  return Math.max(30, Math.min(3600, n))
}

export function formatCustomHour(value: number | undefined): string {
  const hour = Number.isFinite(value) ? Math.max(0, Math.min(23.999, Number(value))) : 12
  return String(Math.round(hour * 1000) / 1000)
}

export function validateAdvancedSettingValue(id: string, raw: string): { ok: true; value: string } | { ok: false; error: string } {
  const def = getAdvancedSetting(id)
  if (!def) return { ok: false, error: `Unknown advanced setting: ${id}` }
  if (def.storage === 'unsupported') return { ok: false, error: `${def.heading} has no verified runtime consumer yet.` }
  if (def.id === 'telemetry_window') {
    const n = Number(raw)
    if (!Number.isFinite(n) || n < 30 || n > 3600) {
      return { ok: false, error: 'Report interval must be between 30 and 3600 frames.' }
    }
    return { ok: true, value: String(Math.round(n)) }
  }
  if (def.id === 'env_time_hour') {
    const hour = Number(raw)
    if (!raw.trim() || !Number.isFinite(hour) || hour < 0 || hour > 23.999) {
      return { ok: false, error: 'Enter a decimal hour between 0 and 23.999 (18.5 = 18:30).' }
    }
    return { ok: true, value: formatCustomHour(hour) }
  }
  const match = def.options.find(o => o.value === raw)
  if (!match) return { ok: false, error: `Invalid option "${raw}" for ${def.heading}.` }
  return { ok: true, value: match.value }
}

export function buildNextPrefs(
  current: ExjinRuntimePrefsShape,
  settingId: string,
  value: string,
): ExjinRuntimePrefsShape {
  const next: ExjinRuntimePrefsShape = {
    telemetryEnabled: !!current.telemetryEnabled,
    adaptivePolicy: current.adaptivePolicy || 'off',
    telemetryWindow: clampTelemetryWindow(current.telemetryWindow),
    translationMode: current.translationMode || 'inherit',
    pcHeapMb: current.pcHeapMb || 'auto',
    framePacingMode: current.framePacingMode || 'default',
    streamPolicy: current.streamPolicy || 'baseline',
    gpuTimestamps: current.gpuTimestamps === true,
    weatherMode: current.weatherMode || 'dynamic',
    timeMode: current.timeMode || 'auto',
    timeHour: Number.isFinite(current.timeHour) ? Math.max(0, Math.min(23.999, Number(current.timeHour))) : 12,
    timeFreeze: !!current.timeFreeze,
  }
  switch (settingId) {
    case 'telemetry_enabled': next.telemetryEnabled = value === 'on'; break
    case 'gpu_timestamps': next.gpuTimestamps = value === 'on'; break
    case 'adaptive_policy': next.adaptivePolicy = value; break
    case 'telemetry_window': next.telemetryWindow = clampTelemetryWindow(value); break
    case 'translation_mode': next.translationMode = value; break
    case 'pc_heap_mb': next.pcHeapMb = value; break
    case 'frame_pacing_mode': next.framePacingMode = value; break
    case 'stream_policy': next.streamPolicy = value; break
    case 'env_weather': next.weatherMode = value; break
    case 'env_time_mode': next.timeMode = value; break
    case 'env_time_hour': {
      const h = Number(value)
      next.timeHour = Number.isFinite(h) ? Math.max(0, Math.min(23.999, h)) : 12
      break
    }
    case 'env_time_freeze': next.timeFreeze = value === 'on'; break
  }
  return next
}

export function defaultAdvancedPrefs(): ExjinRuntimePrefsShape {
  return {
    telemetryEnabled: false,
    adaptivePolicy: 'off',
    telemetryWindow: 300,
    translationMode: 'inherit',
    pcHeapMb: 'auto',
    framePacingMode: 'default',
    streamPolicy: 'baseline',
    gpuTimestamps: false,
    weatherMode: 'dynamic',
    timeMode: 'auto',
    timeHour: 12,
    timeFreeze: false,
  }
}

export function countModifiedAdvancedSettings(
  prefs: ExjinRuntimePrefsShape,
  values: Readonly<Record<string, string | undefined>>,
): number {
  let count = 0
  for (const s of ADVANCED_SETTINGS_SCHEMA) {
    if (s.storage === 'unsupported') continue
    if (resolveRequestedValue(s, prefs, values) !== s.defaultValue) count++
  }
  return count
}
