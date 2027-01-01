import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const {
  LIGHTING_CONTRACT,
  renderLightingPostProcessingCard,
} = await import('../src/exjin/lighting-contract.ts')

const {
  describeEffectivePacingState,
  formatCoveragePct,
  isFlaggedTelemetrySample,
  isUnobservedPacingState,
} = await import('../src/exjin/frame-pacing.ts')

const {
  buildAdvisorRecommendation,
} = await import('../src/exjin/hardware-advisor.ts')

const {
  ADVANCED_CATEGORIES,
  ADVANCED_SETTINGS_SCHEMA,
  buildNextPrefs,
  countModifiedAdvancedSettings,
  defaultAdvancedPrefs,
  getAdvancedSetting,
  resolveEffectiveValue,
  resolveRequestedValue,
  validateAdvancedSettingValue,
} = await import('../src/exjin/advanced-settings-schema.ts')

const {
  renderAdvancedSettingRow,
  renderContextInspector,
} = await import('../src/exjin/control-renderer.ts')

const RTX3050 = {
  gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU',
  arch: 'ampere',
  vendorId: 0x10de,
  vramBytes: 6 * 2 ** 30,
  driverVersion: '572.16',
  logicalCores: 12,
}

test('LIGHTING_CONTRACT keeps unbacked intensity controls omitted and lens flare resolution separate', () => {
  const byId = Object.fromEntries(LIGHTING_CONTRACT.map(c => [c.id, c]))
  for (const id of ['glare_scatter_preset', 'bloom_intensity', 'glare_intensity', 'lens_flare_intensity']) {
    assert.equal(byId[id].status, 'awaiting-mk-contract')
    assert.equal(byId[id].runtimeKey, null)
  }
  assert.equal(byId.lens_flares_screen_res_div_exponent.status, 'supported-resolution-only')
  assert.equal(byId.lens_flares_screen_res_div_exponent.lifecycle, 'live')

  const defaultCard = renderLightingPostProcessingCard({}, false)
  assert.match(defaultCard, /Lighting &amp; Post-Processing/)
  assert.match(defaultCard, /id="lighting-restore-btn"[^>]*disabled/)
  assert.match(defaultCard, /<option value="default" selected>Original \(Default\)<\/option>/)
  assert.equal((defaultCard.match(/<select\b/g) ?? []).length, 1)
  assert.match(defaultCard, /<select id="lighting-flare-resolution"/)
  assert.doesNotMatch(defaultCard, /<input|<select[^>]*(?:intensity|scatter)/i, 'must not expose unbacked intensity inputs')

  const modifiedCard = renderLightingPostProcessingCard({ lens_flares_screen_res_div_exponent: '1' }, false)
  assert.doesNotMatch(modifiedCard, /id="lighting-restore-btn"[^>]*disabled/)
  assert.match(modifiedCard, /<option value="1" selected>/)

  const busyCard = renderLightingPostProcessingCard({ lens_flares_screen_res_div_exponent: '1' }, true)
  assert.match(busyCard, /id="lighting-restore-btn"[^>]*disabled/)
})

test('coverage percentage validation rejects >100% and negative values and preserves unobserved pacing status', () => {
  assert.deepEqual(formatCoveragePct(0), { text: '0.0%', valid: true, invalidOutOfRange: false })
  assert.deepEqual(formatCoveragePct(100), { text: '100.0%', valid: true, invalidOutOfRange: false })
  assert.deepEqual(formatCoveragePct(null), { text: 'Unavailable', valid: false, invalidOutOfRange: false })
  const over = formatCoveragePct(142.5)
  assert.equal(over.valid, false)
  assert.equal(over.invalidOutOfRange, true)
  assert.match(over.text, /Invalid \(142\.5% raw\)/)
  assert.equal(formatCoveragePct(-1).invalidOutOfRange, true)

  assert.equal(isUnobservedPacingState('unobserved'), true)
  assert.equal(isUnobservedPacingState('UNOBSERVED'), true)
  assert.equal(isUnobservedPacingState('baseline'), false)
  assert.equal(describeEffectivePacingState('unobserved'), null)
  assert.match(describeEffectivePacingState('fallback_stale_telemetry') ?? '', /stopped refreshing/)

  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'settings_transition' }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'loading' }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'pause' }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'menu' }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'steady_gameplay' }), false)
})

test('Hardware Advisor distinguishes true DXGI near-budget VRAM, legacy pool readings, presentation, streaming, and non-gameplay phases', () => {
  // True DXGI near-budget VRAM alone (no spill, no host pressure, no streaming stalls): MUST NOT recommend lowering textures/FG/draw distance.
  const calm = buildAdvisorRecommendation(
    RTX3050,
    { frame_generation: '2x' },
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        windowPhase: 'steady_gameplay',
        nativeFps: 50,
        p50Ms: 20,
        p99Ms: 24,
        adapterVramUsedMb: 4700,
        adapterVramBudgetMb: 5120,
        sharedGpuMemMb: 0,
        ramFreeMinMb: 4096,
        commitFreeMinMb: 8192,
      },
    },
  )
  assert.ok(calm)
  assert.ok(calm.measuredFindings.some(f => /do not lower texture quality, draw distance, or disable Frame Generation/i.test(f)))
  assert.ok(!calm.pacingRecommendations.some(p => /Memory pressure \(DXGI adapter VRAM\)/i.test(p)))

  // Legacy title/internal pool readings alone (no DXGI fields) must NOT be mislabeled as DXGI adapter pressure.
  const legacyOnly = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        nativeFps: 44,
        vramPeakMb: 4950,
        vramBudgetMinMb: 5120,
        sharedGpuMemMb: 400,
      },
    },
  )
  assert.ok(legacyOnly.measuredFindings.some(f => /Legacy title\/internal texture pool peak.*not treated as driver adapter pressure/i.test(f)))
  assert.ok(!legacyOnly.pacingRecommendations.some(p => /Memory pressure \(DXGI adapter VRAM\)/i.test(p)))
  assert.ok(!legacyOnly.measuredFindings.some(f => /likely VRAM spill/i.test(f)))

  // Presentation bottleneck points to sync/limiters/FG queue, not textures.
  const present = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        nativeFps: 42,
        p50Ms: 23,
        p99Ms: 30,
        dominantSpikeCause: 'present',
        presentMs: 12,
      },
    },
  )
  assert.ok(present.pacingRecommendations.some(p => /Presentation bottleneck \(dominant spike cause: present\)/i.test(p)))

  // Streaming pressure without VRAM exhaustion points to storage/shader prep/queue.
  const stream = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        nativeFps: 45,
        p50Ms: 22,
        p99Ms: 29,
        adapterVramUsedMb: 3200,
        adapterVramBudgetMb: 5120,
        storageQueueWaiting: 4,
        lateResources: 2,
        dominantSpikeCause: 'residency',
      },
    },
  )
  assert.ok(stream.pacingRecommendations.some(p => /Streaming\/pipeline bottleneck/i.test(p)))
  assert.ok(stream.pacingRecommendations.some(p => /Streaming pressure detected without dedicated VRAM exhaustion/i.test(p)))

  // settings_transition phase excluded from active steady-gameplay advice.
  const transition = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        windowPhase: 'settings_transition',
        nativeFps: 10,
        p50Ms: 90,
        p99Ms: 210,
        adapterVramUsedMb: 5000,
        adapterVramBudgetMb: 5120,
      },
    },
  )
  assert.equal(transition.evidenceSources.telemetry, 'incomplete')
  assert.equal(transition.pacingRecommendations.length, 0)
})

test('Advanced Test Settings schema covers all 7 categories, validates inputs, preserves honest status, and renders no checkboxes', () => {
  assert.deepEqual(
    ADVANCED_CATEGORIES.map(c => c.id),
    [
      'frame_pacing',
      'rendering_streaming',
      'memory',
      'shaders_pipelines',
      'lighting_post',
      'weather_time',
      'experimental_runtime',
    ],
  )

  // Every lighting intensity setting remains honestly unsupported until Windows DXC/dxil validation passes.
  for (const id of [
    'bloom_intensity',
    'glare_intensity',
    'light_scattering_intensity',
    'lens_flare_intensity',
    'volumetric_fog_intensity',
  ]) {
    const def = getAdvancedSetting(id)
    assert.ok(def, `missing schema entry ${id}`)
    assert.equal(def.lifecycle, 'unsupported')
    assert.equal(def.runtimeKey, null)
    assert.equal(validateAdvancedSettingValue(id, 'low').ok, false)
  }

  // Weather & time controls now back onto real environment.rs live hooks with startup env defaults.
  for (const id of ['env_weather', 'env_time_mode', 'env_time_hour', 'env_time_freeze']) {
    const def = getAdvancedSetting(id)
    assert.ok(def, `missing schema entry ${id}`)
    assert.equal(def.storage, 'prefs')
    assert.equal(def.category, 'weather_time')
  }

  // Lens flare resolution shift remains strictly separate from intensity.
  const flareRes = getAdvancedSetting('lens_flares_screen_res_div_exponent')
  assert.ok(flareRes)
  assert.equal(flareRes.category, 'rendering_streaming')
  assert.equal(flareRes.lifecycle, 'live')
  assert.match(flareRes.purpose, /NOT flare, bloom, or glare intensity/i)

  // Validation & prefs transitions preserve unrelated fields, including EXJIN_STREAM_POLICY.
  const defaults = defaultAdvancedPrefs()
  assert.equal(defaults.streamPolicy, 'baseline')
  assert.equal(countModifiedAdvancedSettings(defaults, {}), 0)
  const spDef = getAdvancedSetting('stream_policy')
  assert.ok(spDef)
  assert.equal(spDef.runtimeKey, 'EXJIN_STREAM_POLICY')
  assert.equal(spDef.lifecycle, 'restart')
  assert.equal(validateAdvancedSettingValue('stream_policy', 'baseline').ok, true)
  assert.equal(validateAdvancedSettingValue('stream_policy', 'deadline').ok, true)
  assert.equal(validateAdvancedSettingValue('stream_policy', 'invalid').ok, false)

  const p1 = buildNextPrefs(defaults, 'pc_heap_mb', '64')
  const p2 = buildNextPrefs(p1, 'telemetry_enabled', 'on')
  const p3 = buildNextPrefs(p2, 'telemetry_window', '600')
  const p4 = buildNextPrefs(p3, 'stream_policy', 'deadline')
  assert.equal(p4.pcHeapMb, '64')
  assert.equal(p4.telemetryEnabled, true)
  assert.equal(p4.telemetryWindow, 600)
  assert.equal(p4.streamPolicy, 'deadline')
  assert.equal(resolveRequestedValue(getAdvancedSetting('pc_heap_mb'), p4, {}), '64')
  assert.equal(resolveRequestedValue(spDef, p4, {}), 'deadline')
  assert.equal(countModifiedAdvancedSettings(p4, {}), 4)
  assert.equal(validateAdvancedSettingValue('telemetry_window', '10').ok, false)
  assert.equal(validateAdvancedSettingValue('telemetry_window', '5000').ok, false)
  assert.equal(validateAdvancedSettingValue('telemetry_window', '600').ok, true)
  assert.equal(validateAdvancedSettingValue('frame_pacing_mode', 'bogus').ok, false)
  assert.equal(validateAdvancedSettingValue('frame_pacing_mode', 'balanced').ok, true)

  // Effective state never claims unobserved pacing is active, and shows Flow owner/spike when measured.
  const effUnobs = resolveEffectiveValue(getAdvancedSetting('frame_pacing_mode'), 'balanced', { framePacingEffective: 'unobserved' })
  assert.equal(effUnobs.provenance, 'unobserved')
  assert.match(effUnobs.text, /Unobserved/i)
  const effFlow = resolveEffectiveValue(getAdvancedSetting('frame_pacing_mode'), 'adaptive', {
    framePacingEffective: 'yielded_to_fg',
    flowOwner: 'xess_fg_proxy',
    flowSpikeActive: true,
  })
  assert.equal(effFlow.provenance, 'measured')
  assert.match(effFlow.text, /owner: xess_fg_proxy \(spike\)/)

  // MK 890ba02 mixed phase is flagged non-steady.
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', windowPhase: 'mixed' }), true)
  const mixedAdv = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        windowPhase: 'mixed',
        nativeFps: 18,
      },
    },
  )
  assert.equal(mixedAdv.evidenceSources.telemetry, 'incomplete')

  // Shared control renderer emits radiogroup/switch, never ordinary checkboxes.
  for (const s of ADVANCED_SETTINGS_SCHEMA) {
    const html = renderAdvancedSettingRow(s, resolveRequestedValue(s, defaults, {}), null, false, false)
    assert.ok(!html.includes('type="checkbox"'), `${s.id} must not render an ordinary checkbox`)
  }
  const inspector = renderContextInspector(getAdvancedSetting('frame_pacing_mode'), 'low_latency', 'default', null)
  assert.match(inspector, /Option: Low Latency/)
  assert.match(inspector, /Requested vs Effective/)
  assert.match(inspector, /Hovering or focusing a choice never applies it/)
})

test('v0.1.14 source invariants across Graphics, simplified Control Center, updater z-index, and MK 890ba02 Rust backend', () => {
  const cc = readFileSync(new URL('../src/control-center.ts', import.meta.url), 'utf8')
  const settingsTs = readFileSync(new URL('../src/pages/settings.ts', import.meta.url), 'utf8')
  const shellCss = readFileSync(new URL('../src/shell.css', import.meta.url), 'utf8')
  const telRs = readFileSync(new URL('../src-tauri/src/exjin/telemetry.rs', import.meta.url), 'utf8')
  const exjinRs = readFileSync(new URL('../src-tauri/src/exjin.rs', import.meta.url), 'utf8')
  const updatesTs = readFileSync(new URL('../src/updates.ts', import.meta.url), 'utf8')

  // Control Center is simplified & read-only, with expandable detailed diagnostics and MK 890ba02 labels.
  for (const tok of [
    'isUnobservedPacingState',
    'formatCoveragePct',
    'Window Phase / Event Tag',
    'Unknown (pause state unobserved)',
    'GPU Span Coverage / Mode',
    'frame coverage',
    'out-of-window',
    'DXGI Adapter VRAM (Used / Budget)',
    'Title Pool (Used / Budget — NOT DXGI)',
    'Internal Pool Allocations (Tracked)',
    'Displayed / Presented FPS',
    'XeSS FG PresentStatus (raw counts)',
    'XeLL Sleep (avg / max)',
    'EXJIN Flow (Owner / Deadline / Spike)',
    'Streaming window (EXJIN Stream)',
    'Stream Policy / Heap / Trans.',
    'open-advanced-test',
    'cc-details',
    'Awaiting FLIP',
    'lightingContract',
    'memorySeparation',
    'xefgPresentStatus',
    'gpuSpanDrops',
    'flowScheduler',
    'streamSummary',
  ]) {
    assert.ok(cc.includes(tok), `control-center.ts missing ${tok}`)
  }
  for (const removed of ['id="cc-pref-telemetry"', 'id="cc-pref-policy"', 'id="cc-pref-heap"', 'id="cc-pref-translation"', 'id="cc-pref-window"', 'id="cc-frame-pacing-mode"', 'id="cc-frame-pacing"']) {
    assert.ok(!cc.includes(removed), `control-center.ts must not retain editable ${removed}`)
  }

  // Backend preference persistence & env injection for EXJIN_STREAM_POLICY.
  assert.ok(exjinRs.includes('pub stream_policy: String'))
  assert.ok(exjinRs.includes('cmd.env("EXJIN_STREAM_POLICY", sp);'))
  assert.ok(exjinRs.includes('stream_policy_env_value'))

  // Update progress overlay sits strictly above dropdowns (z-index 100) and drawers (z-index 55).
  const progZ = Number(shellCss.match(/#update-progress\s*\{[^}]*z-index:\s*(\d+)/)?.[1])
  const dropZ = Number(shellCss.match(/\.dropdown-list\s*\{[^}]*z-index:\s*(\d+)/)?.[1])
  assert.ok(progZ > dropZ, `expected #update-progress z-index (${progZ}) > .dropdown-list z-index (${dropZ})`)
  assert.ok(updatesTs.includes('closeDropdown(document)'))

  // Graphics lighting contract card stays wired without duplicating controls.
  assert.ok(settingsTs.includes('renderLightingPostProcessingCard'))
  assert.ok(settingsTs.includes('lighting-restore-btn'))
  assert.ok(settingsTs.includes('lighting-open-overrides-btn'))

  // Rust telemetry parser includes MK 8164eb6 + MK 890ba02 final contract fields.
  for (const field of [
    'internal_vram_mb',
    'window_phase',
    'phase',
    'title_pool_used_mb',
    'title_pool_budget_mb',
    'gpu_exec_out_of_window_spans',
    'presented_fps',
    'xefg_invalid_status',
    'xefg_shown_valid_presents',
    'xefg_telemetry_drops',
    'stream_read_avg_ms',
    'stream_q_oldest_ms',
    'stream_late_resources',
    'stream_missing_resources',
    'flow_deadline_ms',
    'flow_spike_active',
    'flow_owner',
    'adapter_vram_used_mb',
    'adapter_vram_budget_mb',
    'adapter_vram_dedicated_mb',
    'gpu_exec_overflow_drops',
    'gpu_exec_skipped_lists',
    'xefg_presents',
    'xefg_untagged',
    'xefg_pauses',
    'xefg_failed',
    'xefg_sleep_ms',
    'xefg_sleep_max_ms',
    'xefg_last_result',
    'xefg_last_enabled',
    'parses_mk_8164eb6_dxgi_xefg_and_span_split_fields',
    'parses_mk_890ba02_final_contract_fields',
  ]) {
    assert.ok(telRs.includes(field), `telemetry.rs missing ${field}`)
  }
})
