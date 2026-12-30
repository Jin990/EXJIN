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
    'pub startup_likely: bool',
    'pub low_sample_count: bool',
    'pub duplicate_window: bool',
    'pub reproducible_window_count: usize',
    'pub flagged_window_count: usize',
    'parses_mk_v0112_streaming_ram_hysteresis_and_missing_timings_as_none',
    'flags_startup_and_duplicate_windows_for_reproducibility',
  ]) {
    assert.ok(telRs.includes(token), `telemetry.rs missing ${token}`)
  }
})

test('Control Center distinguishes GPU exec vs fence wait, process WS/commit, hygiene banners, and lifecycle badges', () => {
  const cc = read('../src/control-center.ts')
  for (const label of [
    'GPU Execution Time',
    'GPU Fence Wait',
    'Presentation Wait',
    'Process Working Set',
    'Process Commit',
    'RAM Preload Skips / Recoveries',
    'GPU residency (n · avg / max)',
    'Late / missing / churn resources',
    'Window hygiene:',
    'Advisory only',
    'Experimental',
    'Restart required',
    'Unsupported',
    'msOrNa',
    'Budget Source',
  ]) {
    assert.ok(cc.includes(label), `control-center.ts missing ${label}`)
  }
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
})

test('diagnostics-bench filters warmup samples and flags startup, duplicate, and low-sample confounders', () => {
  const filtered = filterReproducibleFrameTimes([200, 180, -1, 16.5, 16.8, 17.0], 2)
  assert.deepEqual(filtered, { kept: [16.5, 16.8, 17.0], excludedWarmup: 2, excludedInvalid: 1 })

  const base = createBenchmarkReport({
    exjinVersion: '0.1.11',
    workload: 'scene-a',
    authorized: true,
    gpu: 'RTX 3050',
    driver: '566.14',
    resolution: '1920x1080',
    consoleProfile: 'series-s',
    upscaler: 'dlss',
    upscalerMode: 'performance',
    frameGenMultiplier: 1,
    startupContaminated: true,
    duplicateWindows: 1,
  }, Array.from({ length: 40 }, () => 20))
  const cand = createBenchmarkReport({
    exjinVersion: '0.1.12',
    workload: 'scene-a',
    authorized: true,
    gpu: 'RTX 3050',
    driver: '566.14',
    resolution: '1920x1080',
    consoleProfile: 'series-s',
    upscaler: 'dlss',
    upscalerMode: 'performance',
    frameGenMultiplier: 1,
  }, Array.from({ length: 40 }, () => 18))

  const cmp = compareBenchmarkReports(base, cand)
  assert.equal(cmp.comparable, false)
  assert.ok(cmp.confounders.includes('Startup/menu contamination flagged'))
  assert.ok(cmp.confounders.includes('Duplicate/overlapping telemetry windows flagged'))
  assert.ok(cmp.confounders.includes('Low sample count (<60 frames)'))
})

test('settings-validator flags explicit visual/streaming overrides replacing Console Default', () => {
  const report = validateConfiguration({
    values: {
      timecycle_quality: 'high',
      texture_streaming_quality: 'high',
      gamma: '18',
      vignette: 'off',
    },
    launch: { console: 'series-s', resolution: '1920x1080' },
  })
  const hit = report.findings.find(f => f.id === 'visual-streaming-overrides-active')
  assert.ok(hit)
  assert.deepEqual(hit.keys, ['timecycle_quality', 'texture_streaming_quality', 'gamma', 'vignette'])
})

test('updater production pinning, cache retirement, and dashboard read-only contract stay intact', () => {
  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /OFFICIAL_REPO:\s*&str\s*=\s*"repos\/Jin990\/EXJIN"/)
  const installRs = read('../src-tauri/src/updater/install.rs')
  assert.match(installRs, /fn retire_shaders\(/)
  const dashboard = read('../src/pages/dashboard.ts')
  assert.match(dashboard, /data-jump-settings="graphics"/)
})
