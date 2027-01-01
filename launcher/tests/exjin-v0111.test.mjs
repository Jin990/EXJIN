import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { resolve } from 'node:path'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const read = rel => readFileSync(resolve(import.meta.dirname, rel), 'utf8')

test('Control Center uses .open class consistently with backdrop, inert, Escape, and focus restore', () => {
  const cc = read('../src/control-center.ts')
  assert.doesNotMatch(cc, /is-open/, 'control-center.ts must not use stale is-open class')
  assert.match(cc, /drawer\.classList\.add\('open'\)/)
  assert.match(cc, /backdrop\?\.classList\.add\('open'\)/)
  assert.match(cc, /drawer\.classList\.remove\('open'\)/)
  assert.match(cc, /backdrop\?\.classList\.remove\('open'\)/)
  assert.match(cc, /frame\.inert = true/)
  assert.match(cc, /frame\.inert = false/)
  assert.match(cc, /event\.key === 'Escape' && el\('control-center-drawer'\)\?\.classList\.contains\('open'\)/)
  assert.match(cc, /if \(restoreFocus\) trigger\?\.focus\(\)/)
  assert.match(cc, /onBeforeOpenPaletteClose\?\.\(\)/)

  const shell = read('../src/shell.ts')
  assert.match(shell, /if \(next\) closeControlCenter\(false\)/)
  assert.match(shell, /wireControlCenterShell\(\(\) => \{ if \(state\.paletteOpen\) setPaletteOpen\(false\) \}\)/)
})

test('Control Center exposes MK 7b0e969 EXJIN_MODE options, frame-unit report interval, and schema v1 fields', () => {
  const cc = read('../src/control-center.ts')
  const advSchema = read('../src/exjin/advanced-settings-schema.ts')
  assert.match(advSchema, /id: 'adaptive_policy'/)
  assert.match(advSchema, /value: 'off'/)
  assert.match(advSchema, /value: 'observe'/)
  assert.match(advSchema, /value: 'experimental'/)
  assert.match(advSchema, /id: 'telemetry_window'/)
  assert.match(advSchema, /30–3600 frames — NOT seconds/)
  assert.match(cc, /droppedSamples/)
  assert.match(cc, /pulseOverheadUs/)
  assert.match(cc, /fgBackend/)
  assert.match(cc, /fgMult/)
  assert.match(cc, /appliedActions/)
  assert.match(cc, /frameGenerationStatus\(w\.fgBackend, w\.fgMult, w\.xefgLastEnabled\)/)
  const evidence = read('../src/exjin/telemetry-evidence.ts')
  assert.match(evidence, /\['off', 'none'\]\.includes\(name\.toLowerCase\(\)\)/)
  assert.match(evidence, /return 'Unknown'/)
  assert.match(evidence, /mult != null && mult >= 2/)

  const telRs = read('../src-tauri/src/exjin/telemetry.rs')
  for (const field of [
    'pub schema_version: Option<u32>',
    'pub dropped_samples: Option<u64>',
    'pub pulse_overhead_us: Option<u64>',
    'pub fg_backend: Option<String>',
    'pub fg_mult: Option<u32>',
    'pub applied_actions: Vec<String>',
    'parses_mk_7b0e969_schema_v1_full_line',
  ]) {
    assert.ok(telRs.includes(field), `telemetry.rs missing ${field}`)
  }

  const exjinRs = read('../src-tauri/src/exjin.rs')
  assert.match(exjinRs, /MIN_TELEMETRY_WINDOW/)
  assert.match(exjinRs, /"observe"/)
  assert.match(exjinRs, /"experimental"/)
})

test('Texture LOD bias warns on numeric override and provides Default (auto) reset everywhere', async () => {
  const { validateConfiguration } = await import('../src/exjin/settings-validator.ts')
  const withBias = validateConfiguration({
    values: { texture_sharpness: '0' },
    launch: { mipBias: -1.0 },
    hardware: null,
    activeRun: false,
  })
  const hit = withBias.findings.find(f => f.id === 'launch-mip-bias-disables-road-fix')
  assert.ok(hit, 'expected warning when launch.mipBias is -1.0')
  assert.match(hit.explanation, /packaged road shader correction/)
  assert.match(hit.suggestedFix, /Default \(auto\)/)

  const autoMode = validateConfiguration({
    values: { texture_sharpness: '0' },
    launch: { mipBias: null },
    hardware: null,
    activeRun: false,
  })
  assert.equal(autoMode.findings.some(f => f.id === 'launch-mip-bias-disables-road-fix'), false)

  const controls = read('../src/controls.ts')
  assert.match(controls, /placeholder: 'Default \(auto\)'/)
  assert.match(controls, /disable the packaged road correction/)

  const render = read('../src/render.ts')
  assert.match(render, /mip-auto-btn[^>]*data-revert-kind="option" data-revert-key="mipBias"/)

  const gfxTop = read('../src/pages/settings/graphics-top.ts')
  assert.match(gfxTop, /id="mip-bias-override-banner"/)
  assert.match(gfxTop, /id="reset-mip-bias" data-revert-kind="option" data-revert-key="mipBias"/)

  const cc = read('../src/control-center.ts')
  assert.match(cc, /id="cc-reset-mipbias"/)
  assert.match(cc, /state\.config\.launch\.mipBias = null/)
})

test('Overlay stacking order keeps update progress modal above drawers and backdrops', () => {
  const styleCss = read('../src/style.css')
  const exjinCss = read('../src/exjin.css')
  const shellCss = read('../src/shell.css')

  const getZ = (src, selector) => {
    const re = new RegExp(`${selector}\\s*\\{[^}]*z-index:\\s*(\\d+)`, 's')
    const m = src.match(re)
    assert.ok(m, `missing z-index for ${selector}`)
    return Number(m[1])
  }

  const backdropZ = getZ(styleCss, '\\.drawer-backdrop')
  const ccBackdropZ = getZ(exjinCss, '#cc-backdrop')
  const paletteZ = getZ(styleCss, '\\.palette-drawer')
  const ccDrawerZ = getZ(exjinCss, '\\.cc-drawer')
  const updateZ = getZ(shellCss, '#update-progress')

  assert.ok(ccBackdropZ > backdropZ, `${ccBackdropZ} must exceed ${backdropZ}`)
  assert.ok(paletteZ > ccBackdropZ, `${paletteZ} must exceed ${ccBackdropZ}`)
  assert.ok(ccDrawerZ > paletteZ, `${ccDrawerZ} must exceed ${paletteZ}`)
  assert.ok(updateZ > ccDrawerZ, `${updateZ} must exceed ${ccDrawerZ}`)
})

test('Control Center Updates tab wires real check and rollback controls while official repo stays pinned', () => {
  const cc = read('../src/control-center.ts')
  assert.match(cc, /id="cc-check-updates"/)
  assert.match(cc, /id="cc-previous-versions"/)
  assert.match(cc, /await checkForUpdates\(true\)/)
  assert.match(cc, /void showPreviousVersions\(\)/)

  const githubRs = read('../src-tauri/src/updater/github.rs')
  assert.match(githubRs, /OFFICIAL_REPO:\s*&str\s*=\s*"repos\/Jin990\/EXJIN"/)

  const installRs = read('../src-tauri/src/updater/install.rs')
  assert.match(installRs, /fn retire_shaders\(/)

  const dashboard = read('../src/pages/dashboard.ts')
  assert.match(dashboard, /data-jump-settings="graphics"/)
})

test('Control Center exposes runtime streaming metrics and keeps missing values unavailable', () => {
  const cc = read('../src/control-center.ts')
  const parser = read('../src-tauri/src/exjin/telemetry.rs')
  for (const [frontend, backend] of [
    ['demandPsoStalls', 'demand_pso_stalls'],
    ['storageReadAvgMs', 'storage_read_avg_ms'],
    ['storageQueueWaiting', 'storage_queue_waiting'],
    ['pendingTextureUpgrades', 'pending_texture_upgrades'],
    ['geometryUploadedMb', 'geometry_uploaded_mb'],
  ]) {
    assert.ok(cc.includes(frontend), frontend)
    assert.ok(parser.includes(backend), backend)
    assert.ok(cc.includes('w.' + frontend + ' != null'), frontend)
  }
  assert.ok(parser.includes('strip_prefix("streaming=")'))
  assert.ok(parser.includes('LongFrameUnattributed'))
})

test('Command-list translation selection is explicit and persisted to the launch environment', () => {
  const cc = read('../src/control-center.ts')
  const advSchema = read('../src/exjin/advanced-settings-schema.ts')
  const advPage = read('../src/pages/advanced-test.ts')
  const core = read('../src-tauri/src/exjin.rs')
  const runner = read('../src-tauri/src/process/runner.rs')
  assert.ok(!cc.includes('id="cc-pref-translation"'), 'editable translation pref moved to Advanced Test Settings')
  assert.ok(advSchema.includes("id: 'translation_mode'"))
  for (const choice of ['inherit', 'direct', 'deferred', 'auto']) {
    assert.ok(advSchema.includes("value: '" + choice + "'"))
    assert.ok(core.includes('"' + choice + '"'))
  }
  assert.ok(advPage.includes("exjin_set_runtime_prefs"))
  assert.ok(advSchema.includes('translationMode'))
  assert.ok(core.includes('cmd.env("LARP_DEFER_LISTS", mode)'))
  assert.ok(core.includes('translation_env_value(&prefs.translation_mode)'))
  assert.ok(core.includes('translation_choice_defaults_to_inherit_and_only_sets_known_values'))
  assert.ok(runner.includes('crate::exjin::apply_runtime_prefs_env'))
})
