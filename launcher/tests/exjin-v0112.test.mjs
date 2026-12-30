import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { resolve } from 'node:path'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const {
  analyzeHardwareCapabilities,
  buildAdvisorRecommendation,
  classifyRamTier,
  classifyVramTier,
} = await import('../src/exjin/hardware-advisor.ts')
const {
  compareBenchmarkReports,
  createBenchmarkReport,
  filterReproducibleFrameTimes,
} = await import('../src/exjin/diagnostics-bench.ts')
const {
  validateConfiguration,
} = await import('../src/exjin/settings-validator.ts')

const read = rel => readFileSync(resolve(import.meta.dirname, rel), 'utf8')
const GIB = 2 ** 30

test('telemetry.rs parses MK v0.1.12 fields, preserves missing timings as None, and flags contaminated windows', () => {
  const telRs = read('../src-tauri/src/exjin/telemetry.rs')
  for (const token of [
    'pub p50_ms: Option<f64>',
    'pub gpu_exec_ms: Option<f64>',
    'pub gpu_wait_ms: Option<f64>',
    'pub present_ms: Option<f64>',
    'pub process_working_set_mb: Option<u32>',
    'pub process_commit_mb: Option<u32>',
    'pub preload_ram_skipped: Option<u64>',
    'pub preload_ram_recoveries: Option<u64>',
    'pub residency_count: Option<u64>',
    'pub residency_avg_ms: Option<f64>',
    'pub residency_max_ms: Option<f64>',
    'pub late_resources: Option<u64>',
    'pub missing_resources: Option<u64>',
    'pub residency_churn: Option<u64>',
    'pub window_id: Option<String>',
    'pub sample_count: u64',
    'pub start_frame: Option<u64>',
    'pub end_frame: Option<u64>',
    'pub window_kind: &\'static str',
    'pub startup_likely: bool',
    'pub low_sample_count: bool',
    'pub duplicate_window: bool',
    'pub overlapping_window: bool',
    'pub repeated_metrics_only: bool',
    'pub build_fingerprint: Option<String>',
    'pub session_id: Option<String>',
    'pub reproducible_window_count: usize',
    'pub flagged_window_count: usize',
    'window_samples',
    'window_start_frame',
    'window_end_frame',
    'Some("disjoint") => "disjoint"',
    'parses_mk_v0112_streaming_ram_hysteresis_and_preserves_measured_zero',
    'distinguishes_repeated_metrics_from_explicit_duplicates_and_overlapping_rolling_windows',
    'parses_mk_0519643_disjoint_window_and_diagnostic_scenario',
    'compute_exec_ms',
    'gpu_exec_dropped_spans',
    'gpu_exec_mode',
    'gpu_exec_alignment',
    'gpu_exec_incomplete',
    'gpu_exec_span_count',
    'gpu_exec_contention_drops',
    'gpu_exec_min_frame',
    'gpu_exec_max_frame',
    'timing_incomplete',
    'exjin-pulse: async runtime hub started',
    'parses_mk_4fd5737_gpu_span_timing_and_hub_reset',
    'accepts_actual_mk_disjoint_schema_and_restarts_session_identity',
  ]) {
    assert.ok(telRs.includes(token), `telemetry.rs missing ${token}`)
  }
  assert.match(telRs, /\} else if !has_breakdown \{\s*"Unavailable"\.to_owned\(\)/, 'missing breakdown fields must not classify as Balanced')
})

test('Control Center distinguishes GPU exec vs fence wait, process WS/commit, hygiene banners, and lifecycle badges', () => {
  const cc = read('../src/control-center.ts')
  const advSchema = read('../src/exjin/advanced-settings-schema.ts')
  for (const label of [
    'Graphics Exec (GPU)',
    'Compute Exec (GPU)',
    'GPU Span Coverage / Mode',
    'list_span_approx',
    'landed_window',
    'Approx',
    'Incomplete',
    'GPU Fence Wait',
    'Presentation Wait',
    'Process Working Set / Commit',
    'RAM Preload Skips / Recoveries',
    'GPU residency (n · avg / max)',
    'Late / missing / churn resources',
    'Window hygiene:',
    'Array.isArray(w.appliedActions)',
    'msOrNa',
    'Budget Source',
    'DXGI Adapter VRAM (Used / Budget)',
    'Title Pool (Used / Budget — NOT DXGI)',
    'Open Advanced Test Settings',
  ]) {
    assert.ok(cc.includes(label), `control-center.ts missing ${label}`)
  }
  assert.ok(advSchema.includes('lens_flares_screen_res_div_exponent'))
  assert.ok(advSchema.includes("id: 'bloom_intensity'"))
  assert.ok(advSchema.includes("id: 'glare_intensity'"))
  assert.ok(!cc.includes('Live GPU timestamp export'), 'outdated unsupported GPU timestamp export text should be removed')
})

test('hardware-advisor covers 4GB, RTX 3050 vs 4050 6GB, 8GB, 10-12GB, 16GB+, RAM tiers, driver budget, and hybrid P/E CPUs', () => {
  assert.equal(classifyVramTier(4), '4 GB')
  assert.equal(classifyVramTier(6), '6 GB')
  assert.equal(classifyVramTier(8), '8 GB')
  assert.equal(classifyVramTier(10), '10–12 GB')
  assert.equal(classifyVramTier(12), '10–12 GB')
  assert.equal(classifyVramTier(16), '16 GB+')

  assert.equal(classifyRamTier(12 * GIB), '< 16 GB')
  assert.equal(classifyRamTier(16 * GIB), '16 GB')
  assert.equal(classifyRamTier(32 * GIB), '32 GB+')

  const rtx3050 = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', vendorId: 0x10de, arch: 'ampere', vramBytes: 6 * GIB, logicalCores: 12 },
    { frame_generation: '2x', ray_reconstruction: 'on' },
    { console: 'series-x', resolution: '2560x1440' },
    16 * GIB,
    { driverBudgetBytes: 4.5 * GIB, commitPressurePct: 86, hybridCpu: true, pCores: 4, eCores: 4 },
  )
  assert.ok(rtx3050)
  assert.equal(rtx3050.evidence, 'owner-control-baseline')
  assert.equal(rtx3050.budgetSource, 'driver-reported')
  assert.equal(rtx3050.ramTier, '16 GB')
  assert.ok(rtx3050.warnings.some(w => /Hybrid P\/E/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /16 GB system RAM/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /commit pressure/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /Driver-reported GPU budget/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /1440p/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /Ray Reconstruction/i.test(w)))
  assert.ok(rtx3050.warnings.some(w => /250–650 MiB/i.test(w)))

  const rtx4050 = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 4050 Laptop GPU', vendorId: 0x10de, arch: 'ada', vramBytes: 6 * GIB, logicalCores: 16 },
    {},
    { console: 'series-s', resolution: '1920x1080' },
    32 * GIB,
  )
  assert.ok(rtx4050)
  assert.equal(rtx4050.evidence, 'untested-starting-point')
  assert.equal(rtx4050.ramTier, '32 GB+')
  assert.match(rtx4050.summary, /RTX 4050/)
  assert.equal(rtx4050.budgetSource, 'estimated-reserve')

  const caps12 = analyzeHardwareCapabilities(
    { gpu: 'NVIDIA GeForce RTX 4070', vendorId: 0x10de, arch: 'ada', vramBytes: 12 * GIB, logicalCores: 16 },
    32 * GIB,
    10.5 * GIB,
  )
  assert.equal(caps12.budgetSource, 'driver-reported')
  assert.equal(caps12.estimatedUsableBudgetGiB, 10.5)
  assert.equal(buildAdvisorRecommendation(undefined, {}, {}), null)
})

test('diagnostics-bench flags FG Off vs 2x, treats empty/non-comparable runs as inconclusive, and flags overlapping/rolling windows', () => {
  const filtered = filterReproducibleFrameTimes([200, 180, -1, 16.5, 16.8, 17.0], 2)
  assert.deepEqual(filtered, { kept: [16.5, 16.8, 17.0], excludedWarmup: 2, excludedInvalid: 1 })
  assert.deepEqual(filterReproducibleFrameTimes(null, 2), { kept: [], excludedWarmup: 0, excludedInvalid: 0 })

  const common = {
    exjinVersion: '0.1.12',
    workload: 'scene-a',
    authorized: true,
    gpu: 'RTX 3050',
    driver: '566.14',
    resolution: '1920x1080',
    consoleProfile: 'series-s',
    upscaler: 'dlss',
    upscalerMode: 'performance',
  }
  const samples80 = Array.from({ length: 80 }, () => 20)

  // Defect 1: FG off vs FG 2x must NOT be comparable and must be inconclusive.
  const fgOff = createBenchmarkReport({ ...common, frameGenMultiplier: 1 }, samples80)
  const fg2x = createBenchmarkReport({ ...common, frameGenMultiplier: 2 }, samples80)
  assert.equal(fg2x.stats.nativeAvgFps, 50)
  assert.equal(fg2x.stats.estimatedDisplayedAvgFps, 100)
  const fgCmp = compareBenchmarkReports(fgOff, fg2x)
  assert.equal(fgCmp.comparable, false)
  assert.equal(fgCmp.summary, 'inconclusive')
  assert.ok(fgCmp.confounders.some(c => /Frame Generation differs/i.test(c)))

  // Defect 2: Empty baseline vs valid candidate must be inconclusive with null deltas, NEVER 'improved'.
  const emptyBase = createBenchmarkReport({ ...common, frameGenMultiplier: 1 }, [])
  const validCand = createBenchmarkReport({ ...common, frameGenMultiplier: 1 }, Array.from({ length: 80 }, () => 16))
  const emptyCmp = compareBenchmarkReports(emptyBase, validCand)
  assert.equal(emptyCmp.comparable, false)
  assert.equal(emptyCmp.summary, 'inconclusive')
  assert.equal(emptyCmp.deltaNativeFps, null)
  assert.equal(emptyCmp.deltaOnePercentLowFps, null)
  assert.equal(emptyCmp.deltaP99Ms, null)

  // Defect 4: Rolling / overlapping windows must be flagged non-comparable & inconclusive.
  const rollingA = createBenchmarkReport({ ...common, frameGenMultiplier: 1, windowMode: 'rolling', overlappingWindows: 1 }, samples80)
  const rollingB = createBenchmarkReport({ ...common, frameGenMultiplier: 1, windowMode: 'independent' }, Array.from({ length: 80 }, () => 15))
  const rollCmp = compareBenchmarkReports(rollingA, rollingB)
  assert.equal(rollCmp.comparable, false)
  assert.equal(rollCmp.summary, 'inconclusive')
  assert.ok(rollCmp.confounders.some(c => /Overlapping telemetry windows/i.test(c)))
  assert.ok(rollCmp.confounders.some(c => /Rolling telemetry windows/i.test(c)))

  // True valid independent comparison with identical FG config still reports improved.
  const baseValid = createBenchmarkReport({ ...common, frameGenMultiplier: 1, windowMode: 'independent' }, samples80)
  const candValid = createBenchmarkReport({ ...common, frameGenMultiplier: 1, windowMode: 'independent' }, Array.from({ length: 80 }, () => 16))
  const okCmp = compareBenchmarkReports(baseValid, candValid)
  assert.equal(okCmp.comparable, true)
  assert.equal(okCmp.summary, 'improved')
  assert.ok(okCmp.deltaNativeFps > 0)
})

test('settings-validator flags explicit visual/streaming overrides replacing Console Default and saves guards non-array IPC', () => {
  const report = validateConfiguration({
    values: {
      timecycle_quality: 'high',
      global_illumination_quality: 'high',
      texture_streaming_quality: 'high',
      tree_quality: 'high',
      lens_flares_screen_res_div_exponent: '1',
      tex_lod_scale_global: '0.5',
      gamma: '18',
      vignette: 'off',
    },
    launch: { console: 'series-s', resolution: '1920x1080' },
  })
  const hit = report.findings.find(f => f.id === 'visual-streaming-overrides-active')
  assert.ok(hit)
  assert.deepEqual(hit.keys, [
    'timecycle_quality',
    'global_illumination_quality',
    'texture_streaming_quality',
    'tree_quality',
    'lens_flares_screen_res_div_exponent',
    'gamma',
    'vignette',
  ])
  assert.match(hit.explanation, /no defect is asserted/i)
  assert.match(hit.explanation, /LARP_LENS_FLARES_ABOVE_RETAIL=1/)

  const lodHit = report.findings.find(f => f.id === 'distant-texture-lod-overrides')
  assert.ok(lodHit)
  assert.deepEqual(lodHit.keys, ['tex_lod_scale_global'])

  const savesTs = read('../src/pages/saves.ts')
  assert.match(savesTs, /Array\.isArray\(found\) \? found : \[\]/)
})

test('startup update banner shows current -> available versions with Dismiss and Update & Restart actions', () => {
  const updates = read('../src/updates.ts')
  assert.match(updates, /v\$\{esc\(version\)\} → v\$\{esc\(available\.latestVersion\)\}/)
  assert.match(updates, /data-action="dismiss-update">\$\{tx\('Dismiss'\)\}/)
  assert.match(updates, /data-action="review-update">\$\{tx\('Update & Restart'\)\}/)
  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /OFFICIAL_REPO:\s*&str\s*=\s*"repos\/Jin990\/EXJIN"/)
  const installRs = read('../src-tauri/src/updater/install.rs')
  assert.match(installRs, /fn retire_shaders\(/)
  const dashboard = read('../src/pages/dashboard.ts')
  assert.match(dashboard, /data-jump-settings="graphics"/)
})
