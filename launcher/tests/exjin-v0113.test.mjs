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
  VRAM_TIER_GUIDANCE,
  buildAdvisorRecommendation,
  computeCpuWorkerAdvice,
} = await import('../src/exjin/hardware-advisor.ts')
const {
  inspectArchiveEntries,
  parseModManifest,
} = await import('../src/exjin/mod-safety.ts')
const {
  assessCacheHealth,
} = await import('../src/exjin/cache-manager.ts')

const read = rel => readFileSync(resolve(import.meta.dirname, rel), 'utf8')
const GIB = 2 ** 30

test('hardware-advisor integrates verified runtime telemetry, marks stale/incomplete data, and advises CPU workers', () => {
  assert.deepEqual(VRAM_TIER_GUIDANCE.map(g => g.tier), ['4 GB', '6 GB', '8 GB', '10–12 GB', '16 GB+'])
  assert.equal(VRAM_TIER_GUIDANCE.find(g => g.tier === '6 GB').evidence, 'owner-control-baseline')
  assert.ok(VRAM_TIER_GUIDANCE.filter(g => g.tier !== '6 GB').every(g => g.evidence === 'untested-starting-point'))

  const hybridAdvice = computeCpuWorkerAdvice(12, '16 GB', true, 4, 4)
  assert.equal(hybridAdvice.advisoryOnly, true)
  assert.equal(hybridAdvice.recommendedSubrenderWorkers, 2)
  assert.match(hybridAdvice.basis, /4P \/ 4E hybrid/)

  const lowRamAdvice = computeCpuWorkerAdvice(16, '< 16 GB', false)
  assert.equal(lowRamAdvice.recommendedSubrenderWorkers, 2)
  assert.match(lowRamAdvice.shaderPrepHint, /<14 GB RAM/)

  const measured = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', vendorId: 0x10de, arch: 'ampere', vramBytes: 6 * GIB, logicalCores: 12 },
    { frame_generation: '2x' },
    { console: 'series-s', resolution: '1920x1080' },
    16 * GIB,
    {
      hybridCpu: true,
      pCores: 4,
      eCores: 4,
      telemetry: {
        isStale: false,
        windowKind: 'disjoint',
        timingIncomplete: false,
        nativeFps: 16.6,
        p99Ms: 78.1,
        bottleneck: 'PresentBound',
        vramPeakMb: 4920,
        vramBudgetMinMb: 5120,
        sharedGpuMemMb: 1319,
        ramFreeMinMb: 376,
        commitFreeMinMb: 1200,
        processCommitMb: 17512,
        fgMeasuredOverheadMb: null,
        fgReservedBudgetMb: 320,
        demandPsoStalls: 2,
        lateResources: 4,
        missingResources: 1,
        residencyChurn: 7,
      },
    },
  )
  assert.ok(measured)
  assert.equal(measured.requiresConfirmation, true)
  assert.equal(measured.preservesProfile, true)
  assert.equal(measured.evidenceSources.vramBudget, 'measured')
  assert.equal(measured.evidenceSources.telemetry, 'measured')
  assert.equal(measured.evidenceSources.fgOverhead, 'estimated')
  assert.ok(measured.measuredFindings.some(f => /native FPS is 16\.6/.test(f)))
  assert.ok(measured.measuredFindings.some(f => /1319 MiB/.test(f)))
  assert.ok(measured.measuredFindings.some(f => /376 MiB/.test(f)))
  assert.ok(measured.measuredFindings.some(f => /demand pipeline stall/.test(f)))
  assert.ok(measured.measuredFindings.some(f => /streaming\/residency pressure/.test(f)))
  assert.ok(measured.measuredFindings.some(f => /estimated, not measured overhead/.test(f)))

  const stale = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', vendorId: 0x10de, arch: 'ampere', vramBytes: 6 * GIB, logicalCores: 12 },
    {},
    { console: 'series-s', resolution: '1920x1080' },
    16 * GIB,
    { telemetry: { isStale: true, nativeFps: 12.0, vramBudgetMinMb: 4000 } },
  )
  assert.equal(stale.evidenceSources.telemetry, 'stale')
  assert.equal(stale.evidenceSources.vramBudget, 'estimated')
  assert.ok(stale.measuredFindings.some(f => /stale/i.test(f)))
})

test('PortWatch is completely removed and Local Mod Manager handles manifests, archives, and uninstalls safely', () => {
  for (const rel of ['../src/exjin/mod-safety.ts', '../src/control-center.ts']) {
    assert.ok(!/portwatch/i.test(read(rel)), `${rel} must not contain PortWatch references`)
  }

  const parsed = parseModManifest(JSON.stringify({
    id: 'weather.rain-control',
    name: 'Rain Control',
    version: '0.2.0',
    category: 'weather',
    requiredLoader: 'vise-luau',
    sha256: 'a'.repeat(64),
  }))
  assert.ok(parsed.manifest)
  assert.equal(parsed.manifest.category, 'weather')
  assert.ok(parsed.warnings.some(w => /metadata only/i.test(w)))
  assert.equal(parsed.errors.length, 0)

  const badManifest = parseModManifest('{not json')
  assert.equal(badManifest.manifest, null)
  assert.ok(badManifest.errors.length > 0)

  const unsafeArchive = inspectArchiveEntries([
    { path: '../evil.dll', uncompressedBytes: 100, compressedBytes: 50 },
    { path: 'C:\\Windows\\System32\\bad.dll', uncompressedBytes: 100, compressedBytes: 50 },
    { path: 'link.asi', uncompressedBytes: 100, compressedBytes: 50, isSymlink: true },
    { path: 'bomb.bin', uncompressedBytes: 200 * 1024 * 1024, compressedBytes: 1024 },
  ])
  assert.equal(unsafeArchive.safe, false)
  assert.ok(unsafeArchive.errors.length >= 4)

  const safeArchive = inspectArchiveEntries([
    { path: 'scripts/demo.luau', uncompressedBytes: 512, compressedBytes: 256 },
    { path: 'bin/plugin.asi', uncompressedBytes: 4096, compressedBytes: 2048 },
    { path: 'exjin-mod.json', uncompressedBytes: 256, compressedBytes: 128 },
  ])
  assert.equal(safeArchive.safe, true)
  assert.deepEqual(safeArchive.executableEntries, ['bin/plugin.asi'])
  assert.deepEqual(safeArchive.scriptEntries, ['scripts/demo.luau'])
  assert.ok(safeArchive.warnings.some(w => /executable\/native/i.test(w)))

  const modRs = read('../src-tauri/src/exjin/mod_import.rs')
  assert.ok(modRs.includes('pub fn preview_local_mod_into'))
  assert.ok(modRs.includes('pub fn uninstall_local_mod_in'))
  assert.ok(modRs.includes('0o120000'))
  assert.ok(modRs.includes('previews_zip_archives_and_requires_confirmed_uninstall'))
  const exjinRs = read('../src-tauri/src/exjin.rs')
  assert.ok(exjinRs.includes('pub async fn exjin_preview_local_mod'))
  assert.ok(exjinRs.includes('pub async fn exjin_uninstall_local_mod'))
  const mainRs = read('../src-tauri/src/main.rs')
  assert.ok(mainRs.includes('exjin::exjin_preview_local_mod'))
  assert.ok(mainRs.includes('exjin::exjin_uninstall_local_mod'))
})

test('cache-manager assessCacheHealth explains compatible reuse, unknown protection, and cleanup status', () => {
  assert.equal(assessCacheHealth([], 0).status, 'empty')

  const healthy = assessCacheHealth([
    { category: 'shader-cache', bytes: 100 * 1024 ** 2, protection: 'protected', compatibility: 'compatible' },
    { category: 'pipeline-cache', bytes: 50 * 1024 ** 2, protection: 'protected', compatibility: 'unknown' },
  ], 0)
  assert.equal(healthy.status, 'healthy')
  assert.ok(healthy.explanations.some(e => /reused across updates/i.test(e)))
  assert.ok(healthy.explanations.some(e => /protected by default/i.test(e)))

  const tempOnly = assessCacheHealth([
    { category: 'shader-cache', bytes: 1024, protection: 'protected', compatibility: 'compatible' },
    { category: 'temporary', bytes: 4096, protection: 'temporary' },
  ], 0)
  assert.equal(tempOnly.status, 'rebuild-available')
  assert.equal(tempOnly.reclaimableSafeBytes, 4096)

  const attention = assessCacheHealth([
    { category: 'shader-cache', bytes: 2048, protection: 'rebuildable', compatibility: 'incompatible' },
  ], 1)
  assert.equal(attention.status, 'attention')
  assert.ok(attention.explanations.some(e => /skipped for security/i.test(e)))
})

test('updates.ts locks EXJIN sidebar and Control Center during install, and Control Center preserves read-only dashboard contract', () => {
  const updates = read('../src/updates.ts')
  assert.ok(updates.includes('.exjin-sidebar'))
  assert.ok(updates.includes('#control-center-drawer'))
  assert.ok(updates.includes('.exjin-titlebar-actions'))
  assert.match(updates, /ccDrawer\.classList\.remove\('open'\)/)

  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /OFFICIAL_REPO:\s*&str\s*=\s*"repos\/Jin990\/EXJIN"/)
  assert.match(githubRs, /if release\.draft \|\| release\.prerelease \{ continue; \}/)

  const cc = read('../src/control-center.ts')
  assert.ok(cc.includes('advisorEvidence'))
  assert.ok(cc.includes('telemetryWindowHygiene'))
  assert.ok(cc.includes('Bloom &amp; Glare Intensity'))
  assert.ok(cc.includes('data-cc-action="preview-mod"'))
  assert.ok(cc.includes('data-cc-toggle-mod'))
  assert.ok(cc.includes('data-cc-uninstall-mod'))
  assert.ok(cc.includes('Cache health:'))

  const dash = read('../src/pages/dashboard.ts')
  assert.ok(dash.includes('data-jump-settings="graphics"'))
})
