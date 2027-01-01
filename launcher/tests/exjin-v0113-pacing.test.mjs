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
  FRAME_PACING_CONTRACT,
  describeEffectivePacingState,
  isFlaggedTelemetrySample,
  renderFrameTimeHistoryChart,
} = await import('../src/exjin/frame-pacing.ts')

const {
  applyConfirmedRecommendation,
  buildAdvisorRecommendation,
} = await import('../src/exjin/hardware-advisor.ts')

const { validateConfiguration } = await import('../src/exjin/settings-validator.ts')

const RTX3050 = {
  gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU',
  arch: 'ampere',
  vendorId: 0x10de,
  vramBytes: 6 * 2 ** 30,
  driverVersion: '572.16',
  logicalCores: 12,
}

test('FRAME_PACING_CONTRACT matches MK dea6b5e verified EXJIN_FRAME_PACING_MODE contract', () => {
  const byId = Object.fromEntries(FRAME_PACING_CONTRACT.map(e => [e.id, e]))
  for (const id of ['default', 'balanced', 'low_latency', 'adaptive']) {
    assert.ok(byId[id], `missing ${id}`)
    assert.equal(byId[id].status, 'supported')
    assert.equal(byId[id].restartRequired, true)
    assert.ok(byId[id].runtimeKey.includes('EXJIN_FRAME_PACING_MODE'))
  }
  assert.equal(byId.default.experimental, false)
  assert.equal(byId.balanced.experimental, false)
  assert.equal(byId.low_latency.experimental, false)
  assert.equal(byId.adaptive.experimental, true)

  assert.match(describeEffectivePacingState('yielded_to_fg') ?? '', /Frame Generation/)
  assert.match(describeEffectivePacingState('yielded_to_reflex_limit') ?? '', /LARP_SL_REFLEX_LIMIT/)
  assert.match(describeEffectivePacingState('fallback_missing_telemetry') ?? '', /EXJIN_TELEMETRY=1/)
  assert.match(describeEffectivePacingState('adaptive_hold_yielded') ?? '', /PresentBound\/GpuBound/)
  assert.equal(describeEffectivePacingState(null), null)
  assert.equal(describeEffectivePacingState('unobserved'), null)
  assert.equal(describeEffectivePacingState('unknown'), null)
  assert.match(describeEffectivePacingState('fallback_stale_telemetry') ?? '', /stopped refreshing/)
  assert.equal(describeEffectivePacingState('  '), null)
})

test('renderFrameTimeHistoryChart handles empty, measured, estimated, flagged, outlier, and XSS inputs', () => {
  const empty = renderFrameTimeHistoryChart([])
  assert.equal(empty.renderedCount, 0)
  assert.match(empty.html, /Unavailable/)

  const nullChart = renderFrameTimeHistoryChart(null)
  assert.equal(nullChart.renderedCount, 0)

  const chart = renderFrameTimeHistoryChart([
    { windowId: 'w1', windowKind: 'disjoint', nativeFps: 60, avgMs: 16.6, p50Ms: 16.2, p95Ms: 19.5, p99Ms: 22.1 },
    { windowId: 'w2<script>', windowKind: 'disjoint', nativeFps: 30, p50Ms: 32.0, p95Ms: 41.0, p99Ms: 320.0, gpuExecDroppedSpans: 2 },
    { windowId: 'w3', windowKind: 'rolling', nativeFps: 45, p50Ms: 22.0, p95Ms: 28.0, p99Ms: 35.0 },
  ])
  assert.equal(chart.renderedCount, 3)
  assert.equal(chart.flaggedCount, 2)
  assert.equal(chart.scaleMaxMs, 250)
  assert.equal(chart.hasEstimatedPoints, true)
  assert.match(chart.html, /<svg[^>]*role="img"/)
  assert.match(chart.html, /16\.7/)
  assert.match(chart.html, /33\.3/)
  assert.match(chart.html, /capped at 250 ms/)
  assert.match(chart.html, /stroke-dasharray="4 2"/)
  assert.match(chart.html, /w2&lt;script&gt;/)
  assert.doesNotMatch(chart.html, /w2<script>/)

  const stale = renderFrameTimeHistoryChart([
    { windowId: 'old1', windowKind: 'disjoint', nativeFps: 60, avgMs: 16.7, p50Ms: 16.5, p95Ms: 18.0, p99Ms: 20.0 },
  ], true)
  assert.equal(stale.flaggedCount, 1)
  assert.match(stale.html, /Historical \/ stale/)

  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', p50Ms: 16.5 }), false)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'independent', startupLikely: true }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', duplicateWindow: true }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', overlappingWindow: true }), true)
  assert.equal(isFlaggedTelemetrySample({ windowKind: 'disjoint', lowSampleCount: true }), true)
})

test('settings-validator includes frame_pacing readback and FPS-limiter/sync conflict findings', () => {
  const report = validateConfiguration({
    values: {
      frame_rate: '30',
      vsync: 'on',
      reflex: 'on',
      frame_pacing: 'off',
      frame_generation: '2x',
      frame_generator: 'dlss',
    },
    launch: { console: 'series-s', resolution: '1920x1080' },
    hardware: RTX3050,
    activeRun: false,
  })
  const rb = report.readback.find(r => r.key === 'frame_pacing')
  assert.ok(rb, 'frame_pacing should be in readback')
  assert.equal(rb.saved, 'off')
  assert.equal(rb.timing, 'live')

  const ids = new Set(report.findings.map(f => f.id))
  assert.ok(ids.has('frame-limiter-sync-stack'))
  assert.ok(ids.has('frame-pacing-off-with-cap'))
  assert.ok(ids.has('frame-rate-low-with-fg'))
})

test('buildAdvisorRecommendation produces evidence-based pacing, FG, limiter, and VRAM pressure advice without auto-applying', async () => {
  const rec = buildAdvisorRecommendation(
    RTX3050,
    {
      frame_rate: '60',
      vsync: 'on',
      reflex: 'boost',
      frame_pacing: 'off',
      frame_generation: '2x',
    },
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      driverBudgetBytes: 5120 * 2 ** 20,
      commitPressurePct: 84.5,
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        nativeFps: 27.0,
        avgMs: 37.0,
        p50Ms: 35.0,
        p95Ms: 58.0,
        p99Ms: 74.0,
        jitterMs: 8.2,
        stalls100: 2,
        stalls250: 0,
        low1Fps: 12.5,
        presentMs: 14.5,
        adapterVramUsedMb: 4700,
        adapterVramBudgetMb: 5120,
        vramPeakMb: 3600,
        vramBudgetMinMb: 5120,
        sharedGpuMemMb: 0,
        ramFreeMinMb: 900,
        commitFreeMinMb: 1500,
        processCommitMb: 16200,
        fgMeasuredOverheadMb: 620,
      },
    },
  )
  assert.ok(rec)
  const joined = rec.pacingRecommendations.join('\n')
  assert.match(joined, /Conflicting FPS limiters/)
  assert.match(joined, /Smooth frame pacing Off/)
  assert.match(joined, /High frame time/)
  assert.match(joined, /Unstable frame pacing/)
  assert.match(joined, /Elevated presentation wait/)
  assert.match(joined, /Memory pressure \(DXGI adapter VRAM\)/)
  assert.match(joined, /Memory pressure \(RAM\)/)
  assert.match(joined, /Memory pressure \(commit\)/)
  assert.match(joined, /measured 620 MiB/)
  assert.equal(rec.evidenceSources.fgOverhead, 'measured')

  // Reserved FG estimate stays distinguished from measured overhead.
  const estRec = buildAdvisorRecommendation(
    RTX3050,
    { frame_generation: '2x' },
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        nativeFps: 55,
        p50Ms: 18,
        p99Ms: 22,
        fgReservedBudgetMb: 600,
      },
    },
  )
  assert.equal(estRec.evidenceSources.fgOverhead, 'reserved-estimate')
  assert.match(estRec.pacingRecommendations.join('\n'), /estimate, not measured/)

  // Stale / warmup telemetry never emits active measured pacing recommendations.
  const staleRec = buildAdvisorRecommendation(
    RTX3050,
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * 2 ** 30,
    {
      telemetry: {
        isStale: true,
        windowKind: 'disjoint',
        nativeFps: 15,
        p50Ms: 65,
        p99Ms: 140,
        adapterVramUsedMb: 5000,
        adapterVramBudgetMb: 5120,
      },
    },
  )
  assert.equal(staleRec.evidenceSources.telemetry, 'stale')
  assert.equal(staleRec.pacingRecommendations.length, 0)

  // Unconfirmed apply never mutates settings.
  let called = false
  const applied = await applyConfirmedRecommendation(rec, false, async () => {
    called = true
    return true
  })
  assert.equal(applied, false)
  assert.equal(called, false)
})

test('Control Center and Rust backend wire MK dea6b5e EXJIN_FRAME_PACING_MODE, spike cause, prep/PSO wait, and preserve invariants', () => {
  const cc = readFileSync(new URL('../src/control-center.ts', import.meta.url), 'utf8')
  const advSchema = readFileSync(new URL('../src/exjin/advanced-settings-schema.ts', import.meta.url), 'utf8')
  const rs = readFileSync(new URL('../src-tauri/src/exjin.rs', import.meta.url), 'utf8')
  const tel = readFileSync(new URL('../src-tauri/src/exjin/telemetry.rs', import.meta.url), 'utf8')
  for (const tok of [
    'Frame Pacing &amp; Memory Advice',
    'CPU Inline / Sleep / Close Delay',
    'CPU Prep / PSO Wait',
    'Dominant Spike Cause',
    'Residency Wait (Window)',
    'Provenance:',
    'describeEffectivePacingState',
    'renderFrameTimeHistoryChart',
    'open-advanced-test',
    'id="cc-reset-mipbias"',
  ]) {
    assert.ok(cc.includes(tok), `control-center.ts missing ${tok}`)
  }
  assert.ok(!cc.includes('id="cc-frame-pacing-mode"'), 'editable frame pacing moved to Advanced Test Settings')
  assert.ok(advSchema.includes("id: 'frame_pacing_mode'"))
  assert.ok(advSchema.includes("id: 'frame_pacing'"))
  assert.ok(advSchema.includes('EXJIN_FRAME_PACING_MODE'))
  assert.ok(readFileSync(new URL('../src/exjin/frame-pacing.ts', import.meta.url), 'utf8').includes('yielded_to_fg'))
  assert.doesNotMatch(cc, /is-open/)
  assert.ok(rs.includes('cmd.env("EXJIN_FRAME_PACING_MODE", fp);'))
  assert.ok(tel.includes('f64_opt("low_1pct_fps")'))
  assert.ok(tel.includes('f64_opt("low_01pct_fps")'))
  assert.ok(tel.includes('str_opt("frame_pacing_effective")'))
  assert.ok(tel.includes('f64_opt("gpu_exec_coverage_pct")'))
  assert.ok(tel.includes('str_opt("spike_cause")'))
})
