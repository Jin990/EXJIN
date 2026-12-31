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
  buildNextPrefs,
  defaultAdvancedPrefs,
  getAdvancedSetting,
  resolveEffectiveControllerAuthority,
  resolveEffectiveValue,
} = await import('../src/exjin/advanced-settings-schema.ts')

const {
  renderAdvancedSettingRow,
  renderContextInspector,
} = await import('../src/exjin/control-renderer.ts')

const {
  validateConfiguration,
} = await import('../src/exjin/settings-validator.ts')

const {
  buildAdvisorRecommendation,
} = await import('../src/exjin/hardware-advisor.ts')

test('resolveEffectiveControllerAuthority mirrors MK v0.1.15 independent EXJIN_MODE / EXJIN_TELEMETRY contract', () => {
  const matrix = [
    ['off', false, 'off', false, 'off'],
    ['off', true, 'off', true, 'off'],
    ['observe', false, 'observe', false, 'observe'],
    ['observe', true, 'observe', true, 'observe'],
    ['experimental', false, 'experimental', false, 'advisory'],
    ['experimental', true, 'experimental', true, 'advisory'],
  ]
  for (const [ap, tel, expMode, expTel, expPolicy] of matrix) {
    const res = resolveEffectiveControllerAuthority({ telemetryEnabled: tel, adaptivePolicy: ap })
    assert.equal(res.controllerMode, expMode, `${ap}/${tel}`)
    assert.equal(res.telemetryActive, expTel, `${ap}/${tel}`)
    assert.equal(res.policyMode, expPolicy, `${ap}/${tel}`)
    assert.equal(res.coupledByPolicy, false, `${ap}/${tel} must be independent`)
  }
  const silentExp = resolveEffectiveControllerAuthority({ telemetryEnabled: false, adaptivePolicy: 'experimental' })
  assert.match(silentExp.explanation, /EXJIN_TELEMETRY=0 suppresses/i)
  const telOnly = resolveEffectiveControllerAuthority({ telemetryEnabled: true, adaptivePolicy: 'off' })
  assert.match(telOnly.explanation, /EXJIN_MODE=off keeps policy authority strictly Off/i)
})

test('resolveEffectiveValue handles all 7 SettingAckState values, disabled telemetry, and pending restarts honestly', () => {
  const framePacingLive = getAdvancedSetting('frame_pacing')
  assert.equal(resolveEffectiveValue(framePacingLive, 'off', null).provenance, 'pending')
  assert.doesNotMatch(resolveEffectiveValue(framePacingLive, 'off', null).text, /Applied live/i)

  // Empty session (0 windows) never claims telemetry is active.
  const telDef = getAdvancedSetting('telemetry_enabled')
  const emptyTel = resolveEffectiveValue(telDef, 'on', { hasSession: false, windowCount: 0 })
  assert.equal(emptyTel.provenance, 'unobserved')
  assert.doesNotMatch(emptyTel.text, /Active in latest session/i)

  // telemetry_active=false must never fabricate readback.
  const disabledTel = resolveEffectiveValue(framePacingLive, 'on', {
    hasSession: true,
    windowCount: 1,
    telemetryActive: false,
    settingsAck: { frame_pacing: { value: 'on', state: 'effective' } },
  })
  assert.equal(disabledTel.provenance, 'unobserved')
  assert.match(disabledTel.text, /Telemetry disabled/i)

  // Verify all 7 MK SettingAckState values + unknown state fallback.
  const sp = getAdvancedSetting('stream_policy')
  const states = [
    ['received', 'pending', /received/i],
    ['written', 'pending', /not proven visually effective/i],
    ['applied', 'measured', /applied/i],
    ['effective', 'measured', /effective/i],
    ['pending_reset', 'pending', /pending frame reset/i],
    ['pending_restart', 'pending', /pending restart/i],
    ['unsupported', 'unsupported', /unsupported/i],
    ['bogus', 'unobserved', /unrecognized/i],
  ]
  for (const [state, expProv, expRe] of states) {
    const res = resolveEffectiveValue(sp, 'deadline', {
      hasSession: true,
      windowCount: 2,
      telemetryActive: true,
      settingsAck: { stream_policy: { value: 'deadline', state } },
      settingsAckSeq: 7,
    })
    assert.equal(res.provenance, expProv, state)
    assert.match(res.text, expRe, state)
  }

  // Out-of-order ack snapshot must NOT override state to effective/applied.
  const ooo = resolveEffectiveValue(sp, 'deadline', {
    hasSession: true,
    windowCount: 2,
    telemetryActive: true,
    ackOutOfOrder: true,
    settingsAck: { stream_policy: { value: 'deadline', state: 'effective' } },
  })
  assert.equal(ooo.provenance, 'unobserved')

  // Pending restart detection when frame_pacing_mode or adaptive_policy changed since latest session.
  const fpMode = getAdvancedSetting('frame_pacing_mode')
  const fpMismatch = resolveEffectiveValue(fpMode, 'balanced', {
    hasSession: true,
    windowCount: 1,
    framePacingMode: 'default',
    framePacingEffective: 'baseline',
  })
  assert.equal(fpMismatch.pendingRestart, true)
  assert.equal(fpMismatch.provenance, 'pending')

  const apDef = getAdvancedSetting('adaptive_policy')
  const apMismatch = resolveEffectiveValue(apDef, 'experimental', {
    hasSession: true,
    windowCount: 1,
    advisoryMode: 'observe',
  }, { telemetryEnabled: true, adaptivePolicy: 'experimental' })
  assert.equal(apMismatch.pendingRestart, true)
  assert.equal(apMismatch.provenance, 'pending')

  // gpu_timestamps prefs toggle
  const nextTs = buildNextPrefs(defaultAdvancedPrefs(), 'gpu_timestamps', 'off')
  assert.equal(nextTs.gpuTimestamps, false)
})

test('settings-validator handles all 7 ack states, stale-session rejection, disabled telemetry, and gpu_timestamps', () => {
  const baseInput = {
    values: {
      frame_pacing: 'off',
      lens_flares_screen_res_div_exponent: '2',
      rain_fix: 'on',
      upscaler: 'dlss',
      draw_scale: '0.8',
    },
    launch: { console: 'series-s', resolution: '1920x1080' },
    activeRun: false,
    runtimePrefs: {
      telemetryEnabled: true,
      adaptivePolicy: 'observe',
      telemetryWindow: 600,
      translationMode: 'direct',
      pcHeapMb: '64',
      framePacingMode: 'balanced',
      streamPolicy: 'deadline',
      gpuTimestamps: false,
    },
  }
  const report = validateConfiguration(baseInput)
  const byKey = Object.fromEntries(report.readback.map(r => [r.key, r]))
  assert.equal(byKey.frame_pacing.matches, false)
  assert.equal(byKey.gpu_timestamps.saved, 'off')
  assert.equal(byKey.gpu_timestamps.source, 'exjin-prefs.json')
  assert.equal(byKey.stream_policy.saved, 'deadline')

  // Stale session ack MUST be rejected.
  const stale = validateConfiguration({
    ...baseInput,
    runtimeAckSessionId: 'sess-old',
    activeSessionId: 'sess-new',
    runtimeAck: { frame_pacing: { value: 'off', state: 'effective' } },
  })
  assert.equal(stale.readback.find(r => r.key === 'frame_pacing').matches, false)
  assert.match(stale.readback.find(r => r.key === 'frame_pacing').effective, /stale session rejected/i)

  // telemetry_active=false MUST withhold readback confirmation.
  const disabled = validateConfiguration({
    ...baseInput,
    telemetryActive: false,
    runtimeAck: { frame_pacing: { value: 'off', state: 'effective' } },
  })
  assert.equal(disabled.readback.find(r => r.key === 'frame_pacing').matches, false)
  assert.match(disabled.readback.find(r => r.key === 'frame_pacing').effective, /telemetry disabled/i)

  // All 7 states: only effective/applied with matching value return matches=true.
  const acked = validateConfiguration({
    ...baseInput,
    runtimeAckSessionId: 'sess-cur',
    activeSessionId: 'sess-cur',
    telemetryActive: true,
    runtimeAck: {
      draw_scale: { value: '0.8', state: 'received' },
      frame_pacing: { value: 'off', state: 'written' },
      stream_policy: { value: 'deadline', state: 'applied' },
      frame_pacing_mode: { value: 'balanced', state: 'effective' },
      upscaler: { value: 'dlss', state: 'pending_reset' },
      lens_flares_screen_res_div_exponent: { value: '2', state: 'pending_restart' },
      rain_fix: { value: 'on', state: 'unsupported' },
    },
  })
  const ak = Object.fromEntries(acked.readback.map(r => [r.key, r]))
  assert.equal(ak.draw_scale.matches, false)
  assert.equal(ak.draw_scale.ackState, 'received')
  assert.equal(ak.frame_pacing.matches, false, 'written must never equal proven effective')
  assert.equal(ak.frame_pacing.ackState, 'written')
  assert.equal(ak.stream_policy.matches, true)
  assert.equal(ak.stream_policy.ackState, 'applied')
  assert.equal(ak.frame_pacing_mode.matches, true)
  assert.equal(ak.frame_pacing_mode.ackState, 'effective')
  assert.equal(ak.upscaler.matches, false)
  assert.equal(ak.upscaler.ackState, 'pending_reset')
  assert.equal(ak.lens_flares_screen_res_div_exponent.matches, false)
  assert.equal(ak.lens_flares_screen_res_div_exponent.ackState, 'pending_restart')
  assert.equal(ak.rain_fix.matches, false)
  assert.equal(ak.rain_fix.ackState, 'unsupported')
})

test('hardware-advisor never silently selects unsupported upscaler on unknown GPU vendor', () => {
  const rec = buildAdvisorRecommendation(
    { gpu: 'Custom Unknown GPU', arch: 'unknown', vramBytes: 8 * 2 ** 30, logicalCores: 8 },
    {},
    { console: 'series-s', resolution: '1920x1080' },
    null,
  )
  assert.ok(rec)
  assert.equal(rec.proposedSettings.upscaler, 'default')
  assert.equal(rec.ramTier, 'unknown')
  assert.equal(rec.requiresConfirmation, true)
})

test('v0.1.15 UI, backend env, telemetry, and updater invariants', () => {
  const cc = readFileSync(new URL('../src/control-center.ts', import.meta.url), 'utf8')
  const adv = readFileSync(new URL('../src/pages/advanced-test.ts', import.meta.url), 'utf8')
  const updPolicy = readFileSync(new URL('../src-tauri/src/exjin/update_policy.rs', import.meta.url), 'utf8')
  const exjinRs = readFileSync(new URL('../src-tauri/src/exjin.rs', import.meta.url), 'utf8')
  const telRs = readFileSync(new URL('../src-tauri/src/exjin/telemetry.rs', import.meta.url), 'utf8')

  assert.doesNotMatch(cc, /cc-beta-optin/)
  assert.doesNotMatch(cc, /report\.readback\.slice\(0, 12\)/)
  assert.match(cc, /GPU Timing Confidence/)
  assert.match(cc, /Effective Runtime Authority/)
  assert.match(cc, /effectiveControllerAuthority/)
  assert.match(cc, /settingsReadback/)
  assert.match(cc, /Settings ack/)
  assert.match(adv, /streaming queue policy/i)
  assert.match(updPolicy, /"exjin-prefs\.json"/)

  // Explicit independent env authority in Rust backend
  assert.match(exjinRs, /cmd\.env_remove\("EXJIN_ADAPTIVE_POLICY"\)/)
  assert.match(exjinRs, /cmd\.env\("EXJIN_MODE", &prefs\.adaptive_policy\)/)
  assert.match(exjinRs, /cmd\.env\("EXJIN_TELEMETRY", if prefs\.telemetry_enabled \{ "1" \} else \{ "0" \}\)/)
  assert.match(exjinRs, /cmd\.env\("EXJIN_GPU_TIMESTAMPS"/)

  // All 7 SettingAckState values + seq + stale-session rejection in Rust telemetry parser
  for (const st of ['received', 'written', 'applied', 'effective', 'pending_reset', 'pending_restart', 'unsupported']) {
    assert.match(telRs, new RegExp(`"${st}"`), `telemetry.rs missing state ${st}`)
  }
  assert.match(telRs, /settings_ack_seq/)
  assert.match(telRs, /stale_session_windows_dropped/)
  assert.match(telRs, /ack_out_of_order/)

  // Supported row always displays Requested vs Effective; 5 DXC-gated lighting intensity controls stay locked.
  const defaults = defaultAdvancedPrefs()
  const row = renderAdvancedSettingRow(getAdvancedSetting('stream_policy'), 'baseline', null, false, false, defaults)
  assert.match(row, /Requested: <code>baseline<\/code>/)
  assert.match(row, /Effective: <code>Unobserved/)
  for (const locked of ['bloom_intensity', 'glare_intensity', 'light_scattering_intensity', 'lens_flare_intensity', 'volumetric_fog_intensity']) {
    const def = getAdvancedSetting(locked)
    assert.equal(def.storage, 'unsupported', `${locked} must stay unsupported`)
    assert.equal(def.controlKind, 'status-only', `${locked} must stay status-only`)
  }

  const insp = renderContextInspector(getAdvancedSetting('telemetry_enabled'), 'off', 'off', null, { telemetryEnabled: false, adaptivePolicy: 'experimental' })
  assert.match(insp, /EXJIN_TELEMETRY=0.*suppressing telemetry logs/i)
})

test('v0.1.15 final environment.rs integration, LARP_WEATHER_FIX warning, reclaim split, lighting variants, and advisor 2.0', () => {
  // 1. Live environment.rs controls are prefs-backed with safe defaults and independent updates.
  const base = defaultAdvancedPrefs()
  assert.equal(base.weatherMode, 'dynamic')
  assert.equal(base.timeMode, 'auto')
  assert.equal(base.timeHour, 12)
  assert.equal(base.timeFreeze, false)

  const wPrefs = buildNextPrefs(base, 'env_weather', 'rain')
  const tPrefs = buildNextPrefs(wPrefs, 'env_time_mode', 'custom')
  const hPrefs = buildNextPrefs(tPrefs, 'env_time_hour', '20.5')
  const fPrefs = buildNextPrefs(hPrefs, 'env_time_freeze', 'on')
  assert.equal(fPrefs.weatherMode, 'rain')
  assert.equal(fPrefs.timeMode, 'custom')
  assert.equal(fPrefs.timeHour, 20.5)
  assert.equal(fPrefs.timeFreeze, true)

  // 2. Validator warns when non-default env is selected without LARP_WEATHER_FIX=1.
  const warnReport = validateConfiguration({
    values: {},
    launch: { console: 'series-s', resolution: '1920x1080', weatherFix: false },
    activeRun: false,
    runtimePrefs: fPrefs,
  })
  assert.ok(warnReport.findings.some(f => f.id === 'env-override-requires-weather-fix'), 'missing weatherFix warning')

  const okReport = validateConfiguration({
    values: {},
    launch: { console: 'series-s', resolution: '1920x1080', weatherFix: true },
    activeRun: false,
    runtimePrefs: fPrefs,
  })
  assert.equal(okReport.findings.some(f => f.id === 'env-override-requires-weather-fix'), false)

  // 3. Hardware Advisor 2.0: low GPU util warning + split empty_heaps_queued vs scratch_arenas_released findings.
  const rec = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', arch: 'ampere', vramBytes: 6 * 2 ** 30, logicalCores: 12 },
    { upscaler: 'dlss' },
    { console: 'series-s', resolution: '1920x1080' },
    null,
    {
      telemetry: {
        windowCount: 2,
        nativeFps: 24,
        gpuUtilPct: 52,
        appliedActions: ['empty_heaps_queued'],
      },
    },
  )
  assert.ok(rec.pacingRecommendations.some(s => /Low GPU utilization.*CPU\/presentation\/limiter bound/i.test(s)))
  assert.ok(rec.measuredFindings.some(s => /empty_heaps_queued.*not yet confirmed/i.test(s)))

  const recBoth = buildAdvisorRecommendation(
    { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', arch: 'ampere', vramBytes: 6 * 2 ** 30, logicalCores: 12 },
    { upscaler: 'dlss' },
    { console: 'series-s', resolution: '1920x1080' },
    null,
    {
      telemetry: {
        windowCount: 2,
        nativeFps: 24,
        appliedActions: ['empty_heaps_queued', 'scratch_arenas_released'],
      },
    },
  )
  assert.ok(recBoth.measuredFindings.some(s => /empty_heaps_queued.*scratch_arenas_released/i.test(s)))

  // 4. Rust & infrastructure invariants across final v0.1.15 files.
  const gpuExjin = readFileSync(new URL('../../crates/larp-gpu/src/exjin.rs', import.meta.url), 'utf8')
  const gpuHost = readFileSync(new URL('../../crates/larp-gpu/src/host.rs', import.meta.url), 'utf8')
  const envRs = readFileSync(new URL('../../apps/larp/src/environment.rs', import.meta.url), 'utf8')
  const hleSettings = readFileSync(new URL('../../crates/larp-hle/src/settings.rs', import.meta.url), 'utf8')
  const gameSettings = readFileSync(new URL('../../crates/larp-game/src/settings.rs', import.meta.url), 'utf8')
  const launcherExjin = readFileSync(new URL('../src-tauri/src/exjin.rs', import.meta.url), 'utf8')
  const lightingRs = readFileSync(new URL('../../crates/larp-gpu/src/exjin/lighting_variant.rs', import.meta.url), 'utf8')
  const ps1 = readFileSync(new URL('../../scripts/validate-exjin-lighting-shaders.ps1', import.meta.url), 'utf8')
  const diagDoc = readFileSync(new URL('../../docs/development/EXJIN_LIGHTING_DIAGNOSTICS.md', import.meta.url), 'utf8')
  const cc = readFileSync(new URL('../src/control-center.ts', import.meta.url), 'utf8')
  const advPage = readFileSync(new URL('../src/pages/advanced-test.ts', import.meta.url), 'utf8')

  assert.match(gpuExjin, /pub struct ReclaimCounts/)
  assert.match(gpuExjin, /pub fn register_release_empty_heaps_split/)
  assert.match(gpuExjin, /"empty_heaps_queued"/)
  assert.match(gpuExjin, /"scratch_arenas_released"/)
  assert.match(gpuHost, /register_release_empty_heaps_split/)
  assert.match(envRs, /register_env_hooks/)
  assert.match(hleSettings, /pub struct EnvCapabilitiesSnapshot/)
  assert.match(hleSettings, /pub fn register_env_hooks/)
  assert.match(gameSettings, /Target::EnvWeather/)
  assert.match(gameSettings, /Target::EnvTimeFreeze/)
  assert.match(launcherExjin, /EXJIN_WEATHER/)
  assert.match(launcherExjin, /EXJIN_TIME_FREEZE/)
  assert.match(launcherExjin, /environment_startup_prefs_inject_and_clear_stale_values/)
  assert.match(lightingRs, /pub fn variant_cache_key/)
  assert.match(lightingRs, /dxil_validated/)
  assert.match(ps1, /ExpectedDxcVersion/)
  assert.match(ps1, /dxil\.dll/)
  assert.match(diagDoc, /22 shader containers/i)
  assert.match(diagDoc, /v0\.1\.14 vs v0\.1\.15/i)
  assert.match(cc, /appliedActions:\s*w\.appliedActions \?\? null/)
  assert.match(advPage, /adv-enable-weather-fix-btn/)
  assert.match(advPage, /adv-reset-env-btn/)
})

