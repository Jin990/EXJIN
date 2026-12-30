// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Single authoritative typed schema, validation, and effective-state contract for
// EXJIN's dedicated Advanced Test Settings page.
//
// Design principles:
// - One validation and persistence source of truth per setting (no duplicates).
// - Strict runtime contract honesty verified against MK commit 890ba024d099f891796ff857c8da8c3c5c2936c9.
// - Never substitutes gamma, HDR brightness, or lens-flare resolution for intensity controls.
// - Preserves saved values across upgrades; defaults stay Safe / Off / Default / Auto / Baseline.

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
export type AdvancedControlKind = 'segmented' | 'switch' | 'select' | 'window-frames' | 'status-only'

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
}

export interface TelemetryEffectiveHint {
  advisoryMode?: string | null
  framePacingMode?: string | null
  framePacingEffective?: string | null
  flowOwner?: string | null
  flowDeadlineMs?: number | null
  flowSpikeActive?: boolean | null
  windowKind?: string | null
  phase?: string | null
  isStale?: boolean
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
    compatibilityNote: 'Balanced and Adaptive yield blocking-flip holds automatically when Frame Generation is active (yielded_to_fg).',
    options: [
      {
        value: 'default',
        optionName: 'Default',
        explanation: 'Leaves EXJIN_FRAME_PACING_MODE unset so the baseline upstream pacer runs untouched.',
        visualImpact: 'None.',
        perfImpact: 'Baseline reference (no extra EXJIN pacing logic).',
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
    recommendedUse: 'Keep Original (Default). Runtime dynamically floors to 2–3 at >1080p or with external upscalers.',
    compatibilityNote: 'Set LARP_LENS_FLARES_ABOVE_RETAIL=1 to opt out of the BrightPass <=270px clamp. Untested upstream key.',
    options: [
      { value: 'default', optionName: 'Original (Default)', explanation: 'Removes manual override so console default and dynamic BrightPass clamp (2–3) apply.', visualImpact: 'Original retail flare buffer scaling.', perfImpact: 'Baseline.', recommendedFor: 'Everyone.' },
      { value: '0', optionName: '0 (1/1x)', explanation: 'Full screen resolution unless clamped to 2–3 at >1080p or external upscaler.', visualImpact: 'Sharpest flares; may enlarge night starbursts if unclamped.', perfImpact: 'Slightly higher fill cost (Unknown exact delta).', recommendedFor: '1080p native inspection only.', experimental: true },
      { value: '1', optionName: '1 (1/2x)', explanation: 'Half resolution along each axis (subject to runtime dynamic floor 2–3).', visualImpact: 'Slightly softer flare buffer.', perfImpact: 'Unknown / minor.', recommendedFor: 'Testing only.' },
      { value: '2', optionName: '2 (1/4x)', explanation: 'Quarter resolution along each axis (matches 1080p/1440p clamp floor).', visualImpact: 'Balanced retail flare size.', perfImpact: 'Unknown / minor.', recommendedFor: '1080p–1440p baseline.' },
      { value: '3', optionName: '3 (1/8x)', explanation: 'Eighth resolution along each axis (matches 4K / external upscaler clamp floor).', visualImpact: 'Compact flare buffer.', perfImpact: 'Unknown / minor.', recommendedFor: '4K or external upscalers.' },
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
      { value: 'experimental', optionName: 'Experimental', explanation: 'Enables bounded adaptive FG reserve caps, tighten-only upload spares, and idle read-pool trimming.', visualImpact: 'None.', perfImpact: 'Unknown until measured on matched steady-gameplay sessions.', recommendedFor: 'Opt-in testing on constrained VRAM/RAM hardware.', experimental: true },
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
    compatibilityNote: 'MK 890ba02 leaves all v0.7.2 pinned shader and pipeline cache inputs completely unchanged.',
    plannedValues: 'Protected (always on)',
    blockerNote: 'Runtime shader preparation mode and lazy pipeline flags remain in Game / Play settings to avoid duplicate conflicting controls.',
    options: [],
  },

  // 5. Lighting and post-processing (honest status — verified absent in MK 890ba02)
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
    recommendedUse: 'Original appearance is preserved by default until MK provides a verified intensity consumer.',
    compatibilityNote: 'Never substituted with gamma, HDR brightness, or lens-flare resolution shift.',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Awaiting MK runtime contract (confirmed absent in MK commit 890ba02).',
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
    blockerNote: 'Awaiting MK runtime contract (confirmed absent in MK commit 890ba02).',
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
    compatibilityNote: 'Distinct from subsurface_scatter_quality (skin scattering).',
    plannedValues: 'Low / Medium / Original',
    blockerNote: 'Awaiting MK runtime contract (confirmed absent in MK commit 890ba02).',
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
    blockerNote: 'Awaiting MK runtime contract (confirmed absent in MK commit 890ba02).',
    options: [],
  },

  // 6. Weather and time (honest status — verified absent in MK 890ba02; only rain_fix exists)
  {
    id: 'weather_override',
    category: 'weather_time',
    heading: 'Weather override',
    purpose: 'Enables/disables overriding the game world weather state.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'off',
    visualImpact: 'Pending runtime implementation (planned: Off / On).',
    perfImpact: 'Unknown — no runtime weather-override consumer exists yet.',
    recommendedUse: 'Unavailable until an authorized runtime weather hook is verified.',
    compatibilityNote: 'Only the build 1.0.2.1 rain_fix compatibility hook exists in crates/larp-hle/src/settings.rs.',
    plannedValues: 'Off / On',
    blockerNote: 'Awaiting MK verified runtime weather-override interface (not present in MK 890ba02).',
    options: [],
  },
  {
    id: 'weather_preset',
    category: 'weather_time',
    heading: 'Weather preset',
    purpose: 'Selects target weather state when Weather override is enabled.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Original / Clear / Sunny / Cloudy / Rain).',
    perfImpact: 'Unknown.',
    recommendedUse: 'Unavailable until Weather override runtime support is verified.',
    compatibilityNote: 'Will require Weather override = On once implemented.',
    plannedValues: 'Original / Clear / Sunny / Cloudy / Rain',
    blockerNote: 'Awaiting MK verified runtime weather-override interface.',
    options: [],
  },
  {
    id: 'time_override',
    category: 'weather_time',
    heading: 'Time override',
    purpose: 'Enables/disables locking or shifting the in-game time of day.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'off',
    visualImpact: 'Pending runtime implementation (planned: Off / On).',
    perfImpact: 'Unknown — no runtime time-override consumer exists yet.',
    recommendedUse: 'Unavailable until an authorized runtime time hook is verified.',
    compatibilityNote: 'No time-of-day runtime setting exists in crates/larp-game/src/settings.rs or larp-hle.',
    plannedValues: 'Off / On',
    blockerNote: 'Awaiting MK verified runtime time-override interface (not present in MK 890ba02).',
    options: [],
  },
  {
    id: 'time_preset',
    category: 'weather_time',
    heading: 'Time of day preset',
    purpose: 'Selects target time of day when Time override is enabled.',
    storage: 'unsupported',
    storageKey: null,
    runtimeKey: null,
    lifecycle: 'unsupported',
    controlKind: 'status-only',
    defaultValue: 'original',
    visualImpact: 'Pending runtime implementation (planned: Original / Morning / Afternoon / Evening / Night).',
    perfImpact: 'Unknown.',
    recommendedUse: 'Unavailable until Time override runtime support is verified.',
    compatibilityNote: 'Will require Time override = On once implemented.',
    plannedValues: 'Original / Morning / Afternoon / Evening / Night',
    blockerNote: 'Awaiting MK verified runtime time-override interface.',
    options: [],
  },

  // 7. Experimental runtime features
  {
    id: 'telemetry_enabled',
    category: 'experimental_runtime',
    heading: 'EXJIN Pulse telemetry',
    purpose: 'Enables asynchronous EXJIN_TELEMETRY=1 session window logging off the presentation thread.',
    storage: 'prefs',
    storageKey: 'telemetryEnabled',
    runtimeKey: 'EXJIN_TELEMETRY',
    lifecycle: 'restart',
    controlKind: 'switch',
    defaultValue: 'off',
    visualImpact: 'None.',
    perfImpact: 'Very low async overhead (measured in microseconds per window via pulse_overhead_us).',
    recommendedUse: 'Turn On when capturing diagnostics, diagnosing stutters, or running A/B tests.',
    compatibilityNote: 'Strictly Off by default. Never silently enabled after launcher updates.',
    options: [
      { value: 'off', optionName: 'Off', explanation: 'Leaves EXJIN_TELEMETRY unset unless Adaptive runtime policy is set to Observe or Experimental.', visualImpact: 'None.', perfImpact: 'Zero telemetry overhead.', recommendedFor: 'Daily gameplay when diagnostics are not needed.' },
      { value: 'on', optionName: 'On', explanation: 'Sets EXJIN_TELEMETRY=1 so Pulse emits DXGI VRAM, XeSS PresentStatus, and frame-time window logs.', visualImpact: 'None.', perfImpact: 'Minimal async overhead (reported as pulse_overhead_us).', recommendedFor: 'Diagnostics, Control Center charts, and Hardware Advisor evidence.' },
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
    case 'adaptive_policy': return prefs.adaptivePolicy || 'off'
    case 'telemetry_window': return String(clampTelemetryWindow(prefs.telemetryWindow))
    case 'translation_mode': return prefs.translationMode || 'inherit'
    case 'pc_heap_mb': return prefs.pcHeapMb || 'auto'
    case 'frame_pacing_mode': return prefs.framePacingMode || 'default'
    case 'stream_policy': return prefs.streamPolicy || 'baseline'
    default: return setting.defaultValue
  }
}

export function resolveEffectiveValue(
  setting: AdvancedSettingDef,
  requested: string,
  telemetry: TelemetryEffectiveHint | null | undefined,
): { text: string; provenance: 'unobserved' | 'historical' | 'measured' | 'pending' | 'unsupported' } {
  if (setting.storage === 'unsupported') {
    return { text: 'Unavailable (no runtime consumer)', provenance: 'unsupported' }
  }
  if (!telemetry) {
    return {
      text: setting.lifecycle === 'live' ? `Requested: ${requested} (live)` : 'Unobserved (awaiting next session)',
      provenance: 'unobserved',
    }
  }
  const hist = !!telemetry.isStale
  if (setting.id === 'frame_pacing_mode') {
    const eff = telemetry.framePacingEffective
    if (!eff || eff === 'unobserved' || eff === 'unknown') {
      return { text: 'Unobserved (awaiting FLIP)', provenance: 'unobserved' }
    }
    const flowSuffix = telemetry.flowOwner && telemetry.flowOwner !== 'unknown'
      ? ` · owner: ${telemetry.flowOwner}${telemetry.flowSpikeActive === true ? ' (spike)' : ''}`
      : ''
    return { text: `${eff}${flowSuffix}`, provenance: hist ? 'historical' : 'measured' }
  }
  if (setting.id === 'adaptive_policy') {
    if (!telemetry.advisoryMode) return { text: 'Unobserved', provenance: 'unobserved' }
    return { text: telemetry.advisoryMode, provenance: hist ? 'historical' : 'measured' }
  }
  if (setting.id === 'telemetry_enabled') {
    return {
      text: hist ? 'Seen in prior session' : 'Active in latest session',
      provenance: hist ? 'historical' : 'measured',
    }
  }
  return {
    text: setting.lifecycle === 'live' ? `Applied live: ${requested}` : 'Unobserved (next launch)',
    provenance: setting.lifecycle === 'live' ? 'pending' : 'unobserved',
  }
}

export function clampTelemetryWindow(raw: unknown): number {
  const n = Math.round(Number(raw))
  if (!Number.isFinite(n)) return 300
  return Math.max(30, Math.min(3600, n))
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
  }
  switch (settingId) {
    case 'telemetry_enabled': next.telemetryEnabled = value === 'on'; break
    case 'adaptive_policy': next.adaptivePolicy = value; break
    case 'telemetry_window': next.telemetryWindow = clampTelemetryWindow(value); break
    case 'translation_mode': next.translationMode = value; break
    case 'pc_heap_mb': next.pcHeapMb = value; break
    case 'frame_pacing_mode': next.framePacingMode = value; break
    case 'stream_policy': next.streamPolicy = value; break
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
