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
  analyzeHardwareCapabilities,
  applyConfirmedRecommendation,
  buildAdvisorRecommendation,
  classifyVramTier,
  detectGpuVendor,
} = await import('../src/exjin/hardware-advisor.ts')
const {
  NO_READER_SETTING_KEYS,
  validateConfiguration,
} = await import('../src/exjin/settings-validator.ts')
const {
  compareBenchmarkReports,
  computeFrameTimeStats,
  createBenchmarkReport,
  formatBenchmarkMarkdown,
  sanitizeBenchmarkReport,
  sanitizeReportText,
} = await import('../src/exjin/diagnostics-bench.ts')
const {
  advanceUpdateSession,
  createUpdateSession,
  isAllowedAssetRedirect,
  isOfficialAssetDownloadUrl,
  isOfficialReleasePageUrl,
  validateProvenanceUrl,
  validateRollbackTarget,
  validateUpdateCandidate,
  verifyChecksumManifest,
} = await import('../src/exjin/update-guard.ts')
const {
  analyzeModHealth,
  isSafeModFileName,
  parseModManifest,
  validateLocalModImport,
} = await import('../src/exjin/mod-safety.ts')
const {
  classifyCacheEntry,
  formatCacheSize,
  planSelectiveCleanup,
  summarizeCaches,
} = await import('../src/exjin/cache-manager.ts')

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const GIB = 2 ** 30

// ---------------------------------------------------------------------------
// 1. Hardware Advisor
// ---------------------------------------------------------------------------
test('hardware-advisor never counts shared RAM as VRAM and requires confirmation', async () => {
  const hw = {
    gpu: 'NVIDIA GeForce RTX 3050 Laptop GPU',
    vendorId: 0x10de,
    arch: 'ampere',
    vramBytes: 6 * GIB,
    driverVersion: '576.02',
    logicalCores: 12,
  }
  assert.equal(detectGpuVendor(hw), 'nvidia')
  const caps = analyzeHardwareCapabilities(hw, 32 * GIB)
  assert.equal(caps.dedicatedVramGiB, 6)
  assert.ok(caps.estimatedUsableBudgetGiB < caps.dedicatedVramGiB)
  assert.equal(caps.hybridHint, true)
  assert.equal(classifyVramTier(caps.dedicatedVramGiB), '6 GB')

  const rec = buildAdvisorRecommendation(hw, { frame_generation: '2x' }, { console: 'series-x' }, 12 * GIB)
  assert.ok(rec)
  assert.equal(rec.requiresConfirmation, true)
  assert.equal(rec.preservesProfile, true)
  assert.equal(rec.evidence, 'owner-control-baseline')
  assert.ok(!Object.hasOwn(rec.proposedSettings, 'frame_generation'))
  assert.ok(rec.warnings.some(w => /Series X/i.test(w)))

  let applied = false
  assert.equal(await applyConfirmedRecommendation(rec, false, async () => { applied = true; return true }), false)
  assert.equal(applied, false)
  assert.equal(await applyConfirmedRecommendation(rec, true, async () => { applied = true; return true }), true)
  assert.equal(applied, true)
})

test('hardware-advisor marks non-6GB tiers as untested starting points', () => {
  const hw = { gpu: 'AMD Radeon RX 7800 XT', vendorId: 0x1002, arch: 'rdna3', vramBytes: 16 * GIB, logicalCores: 16 }
  const rec = buildAdvisorRecommendation(hw, {}, { console: 'series-x' }, 32 * GIB)
  assert.ok(rec)
  assert.equal(rec.tier, '16 GB+')
  assert.equal(rec.evidence, 'untested-starting-point')
})

// ---------------------------------------------------------------------------
// 2. Settings Validator
// ---------------------------------------------------------------------------
test('settings-validator detects conflicts, no-reader keys, and readback timing', () => {
  assert.ok(NO_READER_SETTING_KEYS.includes('texture_quality'))
  const report = validateConfiguration({
    values: {
      draw_scale: '0.6',
      lod_scale: '0.8',
      manual_mip_bias: '-0.5',
      texture_sharpness: 'sharp',
      texture_quality: 'low',
    },
    launch: { console: 'series-s', resolution: '1920x1080' },
    activeRun: true,
  })
  const ids = report.findings.map(f => f.id)
  assert.ok(ids.includes('draw-scale-blocked'))
  assert.ok(ids.includes('mip-bias-overrides-sharpness'))
  assert.ok(report.findings.some(f => f.keys.includes('texture_quality') && f.category === 'no-reader'))
  assert.ok(report.readback.length > 0)
})

// ---------------------------------------------------------------------------
// 3. Benchmark & Diagnostics
// ---------------------------------------------------------------------------
test('diagnostics-bench rejects unauthorized workloads, splits native vs generated FPS, and redacts secrets', () => {
  const baseMeta = {
    exjinVersion: '0.1.9',
    workload: 'user-scene-a',
    authorized: false,
    gpu: 'RTX 3050 Laptop',
    driver: '576.02',
    resolution: '1920x1080',
    consoleProfile: 'series-s',
    upscaler: 'dlss',
    upscalerMode: 'performance',
    frameGenMultiplier: 2,
    notes: 'path C:\\Users\\Alice\\EXJIN token ghp_1234567890abcdefghijklmnop123456 email alice@example.com',
  }
  assert.throws(() => createBenchmarkReport(baseMeta, [16.6, 16.7, 40]))

  const base = createBenchmarkReport({ ...baseMeta, authorized: true }, [16.6, 16.6, 16.6, 55])
  assert.ok(base.stats.generatedAvgFps > base.stats.nativeAvgFps * 1.9)
  assert.equal(base.stats.stallsOver50Ms, 1)
  assert.equal(computeFrameTimeStats([]).samples, 0)

  const cand = createBenchmarkReport({ ...baseMeta, authorized: true, exjinVersion: '0.1.10', resolution: '2560x1440' }, [14, 14, 14, 14])
  const cmp = compareBenchmarkReports(base, cand)
  assert.ok(cmp.confounders.includes('Resolution differs'))

  const clean = sanitizeBenchmarkReport(base)
  assert.doesNotMatch(clean.meta.notes, /Alice|ghp_|alice@example\.com/)
  assert.match(sanitizeReportText('/home/bob/.local/share/exjin'), /<USER>/)
  assert.match(formatBenchmarkMarkdown(clean), /Native avg FPS/)
})

// ---------------------------------------------------------------------------
// 4. Secure Update Manager (update-guard)
// ---------------------------------------------------------------------------
const validUpdate = {
  currentVersion: '0.1.9',
  latestVersion: '0.1.10',
  updateAvailable: true,
  releaseName: 'EXJIN v0.1.10',
  releaseUrl: 'https://github.com/Jin990/EXJIN/releases/tag/v0.1.10',
  notes: 'Release notes',
  assetUrl: 'https://github.com/Jin990/EXJIN/releases/download/v0.1.10/exjin-win64.zip',
  assetSize: 42 * 1024 * 1024,
  checksumsUrl: 'https://github.com/Jin990/EXJIN/releases/download/v0.1.10/SHA256SUMS.txt',
  source: 'api.github.com',
}

test('update-guard enforces official source, redirects, checksums, beta opt-in, provenance, and rollback consent', () => {
  assert.equal(isOfficialReleasePageUrl('https://github.com/Jin990/EXJIN/releases/tag/v0.1.10'), true)
  assert.equal(isOfficialReleasePageUrl('https://github.com/ss-kit/EXJIN-Test/releases/tag/v0.1.10'), false)
  assert.equal(isOfficialAssetDownloadUrl(validUpdate.assetUrl, 'exjin-win64.zip'), true)
  assert.equal(isOfficialAssetDownloadUrl('https://evil.example/exjin-win64.zip', 'exjin-win64.zip'), false)
  assert.equal(isAllowedAssetRedirect('https://release-assets.githubusercontent.com/pkg.zip', 1), true)
  assert.equal(isAllowedAssetRedirect('https://objects.githubusercontent.com/pkg.zip', 3), true)
  assert.equal(isAllowedAssetRedirect('https://objects.githubusercontent.com/pkg.zip', 4), false)
  assert.equal(isAllowedAssetRedirect('https://evil.example/pkg.zip', 1), false)

  const okHash = 'a'.repeat(64)
  const manifest = `${okHash}  exjin-win64.zip\n`
  assert.equal(verifyChecksumManifest(manifest, 'exjin-win64.zip', okHash).ok, true)
  assert.equal(verifyChecksumManifest(manifest, 'exjin-win64.zip', 'b'.repeat(64)).ok, false)
  assert.equal(verifyChecksumManifest(manifest + manifest, 'exjin-win64.zip', okHash).ok, false)

  assert.equal(validateUpdateCandidate(validUpdate).allowed, true)
  assert.equal(validateUpdateCandidate({ ...validUpdate, latestVersion: '0.1.10-beta.1' }).allowed, false)
  assert.equal(
    validateUpdateCandidate(
      { ...validUpdate, latestVersion: '0.1.10-beta.1' },
      { channel: 'beta', allowBetaOptIn: true },
    ).allowed,
    true,
  )
  assert.equal(validateProvenanceUrl('https://github.com/Jin990/EXJIN/attestations/123').valid, true)
  assert.equal(validateProvenanceUrl('https://github.com/ss-kit/EXJIN-Test/attestations/123').valid, false)

  assert.equal(validateRollbackTarget({ ...validUpdate, latestVersion: '0.1.8' }, '0.1.9', false).allowed, false)
  assert.equal(validateRollbackTarget({ ...validUpdate, latestVersion: '0.1.8' }, '0.1.9', true).allowed, true)
})

test('update-guard session recovers cleanly from interrupted downloads and failed installs', () => {
  let s = createUpdateSession('0.1.9')
  s = advanceUpdateSession(s, { type: 'start', targetVersion: '0.1.10' })
  s = advanceUpdateSession(s, { type: 'progress', progress: { stage: 'downloading', message: 'Downloading…', bytes: 1024, total: 4096 } })
  s = advanceUpdateSession(s, { type: 'interrupt', reason: 'Connection reset' })
  assert.equal(s.stage, 'interrupted')
  assert.equal(s.canRetry, true)
  assert.equal(s.preservedUserData, true)

  s = advanceUpdateSession(s, { type: 'start', targetVersion: '0.1.10' })
  s = advanceUpdateSession(s, { type: 'progress', progress: { stage: 'installing', message: 'Installing…', bytes: 4096, total: 4096 } })
  s = advanceUpdateSession(s, { type: 'fail', reason: 'Disk full' })
  assert.equal(s.stage, 'failed')
  assert.equal(s.canRollback, true)
  assert.equal(s.preservedUserData, true)
})

// ---------------------------------------------------------------------------
// 5. Mod Manager Safety
// ---------------------------------------------------------------------------
test('mod-safety blocks traversal, reserved names, symlinks, untrusted downloads, and parses optional manifests', () => {
  assert.equal(isSafeModFileName('../evil.dll').ok, false)
  assert.equal(isSafeModFileName('CON.dll').ok, false)
  assert.equal(isSafeModFileName('my-mod.asi').ok, true)

  const ok = validateLocalModImport({ fileName: 'my-mod.asi', sizeBytes: 1024, sourceOrigin: 'local-file' }, [], true)
  assert.equal(ok.allowed, true)
  assert.equal(ok.autoExecuteAllowed, false)

  const badUntrusted = validateLocalModImport({ fileName: 'my-mod.asi', sizeBytes: 1024, sourceOrigin: 'untrusted-download' }, [], true)
  assert.equal(badUntrusted.allowed, false)
  assert.equal(validateLocalModImport({ fileName: 'my-mod.asi', sizeBytes: 1024, isSymlinkOrReparse: true, sourceOrigin: 'local-file' }, [], true).allowed, false)
  assert.equal(validateLocalModImport({ fileName: 'my-mod.exe', sizeBytes: 1024, sourceOrigin: 'local-file' }, [], true).allowed, false)
  assert.equal(validateLocalModImport({ fileName: 'my-mod.asi', sizeBytes: 1024, sourceOrigin: 'local-file' }, [], false).allowed, false)

  const health = analyzeModHealth({
    folders: [],
    mods: [{ name: 'a.dll', path: 'mods/a.dll', folder: 'mods', enabled: true, conflict: true, shadowed: false, viaViceHook: false }],
    noMods: false,
    warnings: [],
    vise: { enabled: true, canToggle: true, pluginsDir: 'p', scriptsDir: 's', watch: false, plugins: [], scripts: [{ name: 'x.luau', path: 's/x.luau', enabled: true, conflict: false }] },
    updates: {},
  }, false)
  assert.equal(health.conflictCount, 1)
  assert.ok(health.issues.some(i => i.code === 'missing-vise-luau'))

  const mf = parseModManifest(JSON.stringify({ id: 'sample.mod', name: 'Sample', version: '1.0.0', category: 'script', requiredLoader: 'vise-luau' }))
  assert.ok(mf.manifest)
  assert.equal(mf.errors.length, 0)
})

// ---------------------------------------------------------------------------
// 6. Cache Manager
// ---------------------------------------------------------------------------
test('cache-manager classifies buckets and refuses to auto-delete compatible caches or clean while active', () => {
  assert.deepEqual(classifyCacheEntry('shaders/main.shcache', true), { category: 'shader-cache', protection: 'protected' })
  assert.deepEqual(classifyCacheEntry('pipeline/cache.pso', true), { category: 'pipeline-cache', protection: 'protected' })
  assert.deepEqual(classifyCacheEntry('tmp/download.part', true), { category: 'temporary', protection: 'temporary' })
  assert.equal(formatCacheSize(2 * 1024 ** 2), '2.0 MB')

  const buckets = [
    { id: 'sh', label: 'Shader cache', category: 'shader-cache', path: 'shaders', bytes: 500, fileCount: 3, compatibleWithCurrentBuild: true, protection: 'protected', description: '' },
    { id: 'tmp', label: 'Temp files', category: 'temporary', path: 'tmp', bytes: 100, fileCount: 2, compatibleWithCurrentBuild: false, protection: 'temporary', description: '' },
  ]
  const summary = summarizeCaches(buckets)
  assert.equal(summary.totalBytes, 600)
  assert.equal(summary.protectedBytes, 500)
  assert.equal(summary.reclaimableTemporaryBytes, 100)

  const blocked = planSelectiveCleanup(buckets, ['tmp'], { gameRunning: true, shaderPrepRunning: false, updateInstalling: false, userConfirmed: true })
  assert.equal(blocked.allowed, false)

  const safe = planSelectiveCleanup(buckets, ['sh', 'tmp'], { gameRunning: false, shaderPrepRunning: false, updateInstalling: false, userConfirmed: true })
  assert.equal(safe.allowed, true)
  assert.deepEqual(safe.selectedIds, ['tmp'])
  assert.deepEqual(safe.skippedProtectedIds, ['sh'])
  assert.equal(safe.automaticDeletion, false)
})

// ---------------------------------------------------------------------------
// 7. v0.1.10 UI & Security Regressions
// ---------------------------------------------------------------------------
test('Control Center Graphics Profile chips are read-only while navigation actions remain interactive', () => {
  const dash = read('../src/pages/dashboard.ts')
  assert.doesNotMatch(dash, /data-action="graphics-preset"/)
  assert.match(dash, /class="dash-preset-pill is-readonly/)
  assert.match(dash, /data-jump-settings="graphics"/)
  assert.match(dash, /data-jump-settings="advanced"/)
  assert.match(dash, /id="dash-runtime-action"/)
  assert.match(dash, /id="dash-update-action"/)
  assert.match(dash, /id="dash-theme-action"/)
})

test('shader drawer exposes inline progressbar, pct, and ETA elements', () => {
  const play = read('../src/pages/play.ts')
  for (const id of ['shader-drawer-pct', 'shader-drawer-eta', 'shader-drawer-track', 'shader-drawer-fill']) {
    assert.match(play, new RegExp(id))
  }
})

test('update modal sits outside .exjin-workspace and Support EXJIN uses allowlisted Buy Me a Coffee URL', () => {
  const shell = read('../src/shell.ts')
  assert.match(shell, /id="sidebar-support-btn"[^>]*data-action="open-link" data-link="support"/)
  const workspaceClose = shell.indexOf('</main>')
  const progressIdx = shell.indexOf('id="update-progress"')
  assert.ok(progressIdx > workspaceClose)
  assert.match(shell, /id="update-progress" role="dialog" aria-modal="true"/)

  const mainRs = read('../src-tauri/src/main.rs')
  assert.match(mainRs, /\("support",\s*"https:\/\/buymeacoffee\.com\/jin990"\)/)
})

test('Control Center drawer and all 7 native Rust EXJIN IPC commands are wired end-to-end', () => {
  const shell = read('../src/shell.ts')
  assert.match(shell, /id="control-center-trigger"/)
  assert.match(shell, /controlCenterMarkup\(icons\.close, icons\.spark\)/)
  assert.match(shell, /wireControlCenterShell\(/)

  const cc = read('../src/control-center.ts')
  for (const cmd of [
    'exjin_system_snapshot',
    'exjin_scan_caches',
    'exjin_clean_caches',
    'exjin_import_local_mod',
    'exjin_read_session_telemetry',
    'exjin_export_diagnostics_bundle',
    'exjin_update_policy',
  ]) {
    assert.match(cc, new RegExp(cmd), `control-center.ts missing ${cmd}`)
  }

  const mainRs = read('../src-tauri/src/main.rs')
  assert.match(mainRs, /^mod exjin;/m)
  for (const cmd of [
    'exjin::exjin_system_snapshot',
    'exjin::exjin_scan_caches',
    'exjin::exjin_clean_caches',
    'exjin::exjin_import_local_mod',
    'exjin::exjin_read_session_telemetry',
    'exjin::exjin_export_diagnostics_bundle',
    'exjin::exjin_update_policy',
  ]) {
    assert.match(mainRs, new RegExp(cmd), `main.rs missing ${cmd}`)
  }

  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /const OFFICIAL_REPO: &str = "repos\/Jin990\/EXJIN";/)
  assert.match(githubRs, /crate::exjin::update_policy::MAX_REDIRECT_HOPS/)
  assert.match(githubRs, /crate::exjin::update_policy::ALLOWED_CDN_HOSTS/)
  assert.match(githubRs, /crate::exjin::update_policy::is_channel_allowed/)
  assert.match(githubRs, /crate::exjin::update_policy::parse_strict_sha256/)

  const telRs = read('../src-tauri/src/exjin/telemetry.rs')
  for (const field of [
    'real_fps=',
    'p50_ms',
    'p95_ms',
    'p99_ms',
    'stalls_50',
    'stalls_100',
    'stalls_250',
    'vram_peak_mb',
    'vram_budget_min_mb',
    'ram_free_min_mb',
    'commit_free_min_mb',
    'pressure_max',
    'exjin-pulse-v2',
    'generated_fps',
    'displayed_fps',
    'fg_overhead_mb',
    'fg_reserve_mb',
    'is_stale',
  ]) {
    assert.match(telRs, new RegExp(field), `telemetry.rs missing MK c9733fa field ${field}`)
  }
})

test('filesystem security regressions: backend-resolved roots, ancestor link checks, NamedTempFile, and cache preservation', () => {
  const exjinRs = read('../src-tauri/src/exjin.rs')
  assert.match(exjinRs, /config::Config::load\(base\)/)
  assert.match(exjinRs, /mods::validate_extra_dir/)
  assert.match(exjinRs, /state\.runner\.busy\(\)/)
  assert.match(exjinRs, /state\.benchmark\.active\.load/)
  assert.match(exjinRs, /updater::busy\(\)/)
  assert.match(exjinRs, /exjin_get_runtime_prefs/)
  assert.match(exjinRs, /exjin_set_runtime_prefs/)
  assert.match(exjinRs, /telemetry_enabled:\s*false/)
  assert.match(exjinRs, /adaptive_policy:\s*default_policy_mode\(\)/)
  // No arbitrary frontend-supplied config or target_dir root parameters in mutating commands.
  assert.doesNotMatch(exjinRs, /pub async fn exjin_clean_caches\([^)]*config:\s*Config/)
  assert.doesNotMatch(exjinRs, /pub target_dir:\s*String/)

  const cacheRs = read('../src-tauri/src/exjin/cache.rs')
  assert.match(cacheRs, /path\.ancestors\(\)/)
  assert.match(cacheRs, /Component::ParentDir/)
  assert.match(cacheRs, /DirectStorageCache/)
  assert.match(cacheRs, /ImageCache/)
  assert.match(cacheRs, /PipelineCache/)
  assert.match(cacheRs, /ShaderCache/)
  assert.match(cacheRs, /canonicalize\(\)/)
  // Never infer incompatibility merely from .old/.bak/obsolete filename substrings.
  assert.doesNotMatch(cacheRs, /lower\.contains\("\.old"\)|lower\.contains\("\.bak"\)|lower\.contains\("obsolete"\)/)

  const modRs = read('../src-tauri/src/exjin/mod_import.rs')
  assert.match(modRs, /NamedTempFile::new_in/)
  assert.match(modRs, /persist_noclobber/)
  assert.doesNotMatch(modRs, /exjin-tmp-\{\}/)
  assert.match(modRs, /COM|LPT/)
  assert.match(modRs, /"¹"/)
  assert.match(modRs, /Explicit user consent is required before importing scripted mods/)
  assert.match(modRs, /auto_executed:\s*false/)

  const runnerRs = read('../src-tauri/src/process/runner.rs')
  assert.match(runnerRs, /apply_runtime_prefs_env/)
})


