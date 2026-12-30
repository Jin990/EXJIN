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
  assert.match(defaultCard, /Original \(default\)/)
  assert.doesNotMatch(defaultCard, /<select|<input/i, 'must not expose unbacked intensity inputs')

  const modifiedCard = renderLightingPostProcessingCard({ lens_flares_screen_res_div_exponent: '1' }, false)
  assert.doesNotMatch(modifiedCard, /id="lighting-restore-btn"[^>]*disabled/)
  assert.match(modifiedCard, /<code>1<\/code>/)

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

test('Hardware Advisor distinguishes near-budget VRAM alone, presentation, streaming, and non-gameplay phases', () => {
  // Near-budget VRAM alone (no spill, no host pressure, no streaming stalls): MUST NOT recommend lowering textures/FG/draw distance.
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
        vramPeakMb: 4700,
        vramBudgetMinMb: 5120,
        sharedGpuMemMb: 0,
        ramFreeMinMb: 4096,
        commitFreeMinMb: 8192,
      },
    },
  )
  assert.ok(calm)
  assert.ok(calm.measuredFindings.some(f => /do not lower texture quality, draw distance, or disable Frame Generation/i.test(f)))
  assert.ok(!calm.pacingRecommendations.some(p => /Memory pressure \(dedicated VRAM\)/i.test(p)))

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
        vramPeakMb: 3200,
        vramBudgetMinMb: 5120,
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
        vramPeakMb: 5000,
        vramBudgetMinMb: 5120,
      },
    },
  )
  assert.equal(transition.evidenceSources.telemetry, 'incomplete')
  assert.equal(transition.pacingRecommendations.length, 0)
})

test('v0.1.14 source invariants across Graphics, Control Center, and Rust telemetry parser', () => {
  const cc = readFileSync(new URL('../src/control-center.ts', import.meta.url), 'utf8')
  const settingsTs = readFileSync(new URL('../src/pages/settings.ts', import.meta.url), 'utf8')
  const telRs = readFileSync(new URL('../src-tauri/src/exjin/telemetry.rs', import.meta.url), 'utf8')

  for (const tok of [
    'isUnobservedPacingState',
    'formatCoveragePct',
    'Window Phase / Event Tag',
    'GPU Span Coverage / Mode',
    'frame coverage',
    'Adapter VRAM Peak / Budget Min (DXGI)',
    'Internal Pool Allocations (Tracked)',
    'Awaiting FLIP',
    'lightingContract',
  ]) {
    assert.ok(cc.includes(tok), `control-center.ts missing ${tok}`)
  }
  assert.ok(settingsTs.includes('renderLightingPostProcessingCard'))
  assert.ok(settingsTs.includes('lighting-restore-btn'))
  assert.ok(settingsTs.includes('lighting-open-overrides-btn'))
  assert.ok(telRs.includes('internal_vram_mb'))
  assert.ok(telRs.includes('window_phase'))
})
