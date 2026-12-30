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

test('Advisor 2.0 validates telemetry ranges, separates historical/mismatched/incomplete data, and avoids false shared-GPU overflow claims', () => {
  assert.deepEqual(VRAM_TIER_GUIDANCE.map(g => g.tier), ['4 GB', '6 GB', '8 GB', '10–12 GB', '16 GB+'])
  assert.equal(VRAM_TIER_GUIDANCE.find(g => g.tier === '6 GB').evidence, 'owner-control-baseline')
  assert.ok(VRAM_TIER_GUIDANCE.filter(g => g.tier !== '6 GB').every(g => g.evidence === 'untested-starting-point'))

  const hybridAdvice = computeCpuWorkerAdvice(12, '16 GB', true, 4, 4)
  assert.equal(hybridAdvice.advisoryOnly, true)
  assert.equal(hybridAdvice.recommendedSubrenderWorkers, 2)
  assert.match(hybridAdvice.basis, /4P \/ 4E hybrid/)

  const baseHw = { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', vendorId: 0x10de, arch: 'ampere', vramBytes: 6 * GIB, logicalCores: 12 }

  // Shared GPU memory WITHOUT >=90% VRAM budget use or >75% shared budget use is NOT proof of overflow.
  const neutralShared = buildAdvisorRecommendation(baseHw, { frame_generation: '2x' }, { console: 'series-s', resolution: '1920x1080' }, 16 * GIB, {
    telemetry: {
      isStale: false,
      windowKind: 'disjoint',
      timingIncomplete: false,
      nativeFps: 38.0,
      vramPeakMb: 3500,
      vramBudgetMinMb: 5120,
      sharedGpuMemMb: 700,
      sharedGpuBudgetMb: 8192,
      fgMeasuredOverheadMb: null,
      fgReservedBudgetMb: 320,
    },
  })
  assert.equal(neutralShared.evidenceSources.telemetry, 'measured')
  assert.equal(neutralShared.evidenceSources.fgOverhead, 'reserved-estimate')
  assert.ok(neutralShared.measuredFindings.some(f => /not proof of VRAM overflow/i.test(f)))
  assert.ok(neutralShared.measuredFindings.some(f => /policy reservation, NOT measured overhead/i.test(f)))

  // Shared GPU memory WITH >=90% DXGI adapter VRAM budget use reports likely VRAM spill.
  const spill = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s', resolution: '1920x1080' }, 16 * GIB, {
    telemetry: {
      isStale: false,
      windowKind: 'disjoint',
      timingIncomplete: false,
      nativeFps: 16.6,
      adapterVramUsedMb: 4920,
      adapterVramBudgetMb: 5120,
      sharedGpuMemMb: 1319,
      ramFreeMinMb: 376,
      commitFreeMinMb: 1200,
      processCommitMb: 17512,
      demandPsoStalls: 2,
      lateResources: 4,
      missingResources: 1,
      residencyChurn: 7,
    },
  })
  assert.ok(spill.measuredFindings.some(f => /likely VRAM spill/i.test(f)))
  assert.ok(spill.measuredFindings.some(f => /native FPS is 16\.6/i.test(f)))

  // Mismatched build/profile & historical session & warmup/low-sample/NaN values must NOT drive active advice.
  const mismatched = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s' }, 16 * GIB, {
    telemetry: { buildFingerprint: 'old123', expectedBuildFingerprint: 'new456', nativeFps: 10.0, vramBudgetMinMb: 4000 },
  })
  assert.equal(mismatched.evidenceSources.telemetry, 'mismatched')
  assert.equal(mismatched.evidenceSources.vramBudget, 'estimated')

  const profMismatch = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s' }, 16 * GIB, {
    telemetry: { activeProfile: 'Ultra', configuredProfile: 'RTX 6GB', nativeFps: 11.0 },
  })
  assert.equal(profMismatch.evidenceSources.telemetry, 'mismatched')

  const historical = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s' }, 16 * GIB, {
    telemetry: { sameSession: false, nativeFps: 12.0, vramBudgetMinMb: 4000 },
  })
  assert.equal(historical.evidenceSources.telemetry, 'historical')

  const warmup = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s' }, 16 * GIB, {
    telemetry: { startupLikely: true, nativeFps: 8.0, vramBudgetMinMb: NaN },
  })
  assert.equal(warmup.evidenceSources.telemetry, 'incomplete')
  assert.equal(warmup.evidenceSources.vramBudget, 'estimated')

  const stale = buildAdvisorRecommendation(baseHw, {}, { console: 'series-s' }, 16 * GIB, {
    telemetry: { isStale: true, nativeFps: 12.0, vramBudgetMinMb: 4000 },
  })
  assert.equal(stale.evidenceSources.telemetry, 'stale')
})

test('Local Mod Manager enforces preview binding, source-change rejection, Rust ZIP checks, VISE routing, and disabled mod uninstall', () => {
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

  const unsafeArchive = inspectArchiveEntries([
    { path: '../evil.dll', uncompressedBytes: 100, compressedBytes: 50 },
    { path: 'C:\\Windows\\System32\\bad.dll', uncompressedBytes: 100, compressedBytes: 50 },
    { path: 'link.asi', uncompressedBytes: 100, compressedBytes: 50, isSymlink: true },
    { path: 'bomb.bin', uncompressedBytes: 200 * 1024 * 1024, compressedBytes: 1024 },
  ])
  assert.equal(unsafeArchive.safe, false)
  assert.ok(unsafeArchive.errors.length >= 4)

  const modRs = read('../src-tauri/src/exjin/mod_import.rs')
  for (const tok of [
    'preview_sha256',
    'preview_size_bytes',
    'preview_destination_kind',
    'Run the security preview before importing a mod.',
    'Source file changed after security preview',
    'Destination changed after security preview',
    'has_case_insensitive_file',
    'Duplicate or case-colliding archive entry',
    'stored-only',
    'vise-scripts',
    'extract_vise_scripts_transactional',
    'uninstall_exact_mod_file',
    'in_disabled_subdir',
    '0o120000',
    'check_destination_compatibility',
    'enforces_preview_binding_source_change_archive_validation_and_vise_layout',
  ]) {
    assert.ok(modRs.includes(tok), `mod_import.rs missing ${tok}`)
  }

  const exjinRs = read('../src-tauri/src/exjin.rs')
  assert.ok(exjinRs.includes('EXJIN_PC_HEAP_MB'))
  assert.ok(exjinRs.includes('resolve_trusted_mod_destination'))
  assert.ok(exjinRs.includes('mods::list(&cfg)'))
  assert.ok(exjinRs.includes('ModDestinationKind::ViseScript'))

  const cc = read('../src/control-center.ts')
  const advSchema = read('../src/exjin/advanced-settings-schema.ts')
  for (const tok of [
    'resetModPreviewState()',
    'modPreviewSeq',
    'seq !== modPreviewSeq',
    'previewSha256: modPreview.sha256',
    'previewSizeBytes: modPreview.sizeBytes',
    'previewDestinationKind: modPreview.destinationKind',
    'data-cc-uninstall-path',
    'data-cc-toggle-vise',
    'stored-only',
    'id="cc-mod-dest"',
    'Translation-profile distrust',
    '1% / 0.1% Low FPS',
    'Average Frame Time',
  ]) {
    assert.ok(cc.includes(tok), `control-center.ts missing ${tok}`)
  }
  assert.ok(!cc.includes('id="cc-pref-heap"'), 'PC Buffer Heap moved to Advanced Test Settings')
  assert.ok(advSchema.includes('EXJIN_PC_HEAP_MB'))
})

test('cache-manager health, telemetry distrust detection, and update dialog locking work cleanly', () => {
  assert.equal(assessCacheHealth([], 0).status, 'empty')
  const attention = assessCacheHealth([
    { category: 'shader-cache', bytes: 2048, protection: 'rebuildable', compatibility: 'incompatible' },
  ], 1)
  assert.equal(attention.status, 'attention')
  assert.ok(attention.explanations.some(e => /skipped for security/i.test(e)))

  const telRs = read('../src-tauri/src/exjin/telemetry.rs')
  assert.ok(telRs.includes('detect_translation_distrust'))
  assert.ok(telRs.includes('translation_profile_distrusted'))
  assert.ok(telRs.includes('low_1_fps'))
  assert.ok(telRs.includes('low_0_1_fps'))
  assert.ok(telRs.includes('avg_ms'))
  assert.ok(telRs.includes('detects_translation_distrust_and_parses_optional_low_fps'))

  const updates = read('../src/updates.ts')
  assert.ok(updates.includes('.exjin-sidebar'))
  assert.ok(updates.includes('#control-center-drawer'))
  assert.ok(updates.includes("dlg.close('cancel')"))

  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /OFFICIAL_REPO:\s*&str\s*=\s*"repos\/Jin990\/EXJIN"/)
  assert.match(githubRs, /if release\.draft \|\| release\.prerelease \{ continue; \}/)

  const dash = read('../src/pages/dashboard.ts')
  assert.ok(dash.includes('data-jump-settings="graphics"'))
})
