import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'
registerHooks({ resolve(specifier, context, next) {
  return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
}})
const { validateConfiguration } = await import('../src/exjin/settings-validator.ts')
const { getAdvancedSetting, resolveEffectiveValue, defaultAdvancedPrefs, buildNextPrefs } = await import('../src/exjin/advanced-settings-schema.ts')
const { buildAdvisorRecommendation } = await import('../src/exjin/hardware-advisor.ts')
const prefs = { telemetryEnabled: true, adaptivePolicy: 'off', telemetryWindow: 300, weatherMode: 'dynamic', timeHour: 12 }
const ack = {
  controller_mode: { value: 'off', state: 'applied' },
  telemetry_active: { value: 'true', state: 'applied' },
  env_time_hour: { value: '12.00', state: 'applied' },
  env_weather: { value: 'clear', state: 'written' },
}
test('runtime aliases, numeric time and weather conflict are reported without inventing application', () => {
  const report = validateConfiguration({ values: { env_weather: 'clear' }, launch: {}, runtimePrefs: prefs, runtimeAck: ack })
  const rows = Object.fromEntries(report.readback.map(row => [row.key, row]))
  assert.equal(rows.adaptive_policy.matches, true)
  assert.equal(rows.telemetry_enabled.matches, true)
  assert.equal(rows.env_time_hour.matches, true)
  assert.equal(rows.env_weather.matches, false)
  assert.ok(report.findings.some(f => f.id === 'weather-request-mismatch'))
  const hint = { hasSession: true, telemetryActive: true, settingsAck: ack }
  assert.equal(resolveEffectiveValue(getAdvancedSetting('adaptive_policy'), 'off', hint).provenance, 'measured')
  assert.equal(resolveEffectiveValue(getAdvancedSetting('telemetry_enabled'), 'on', hint).provenance, 'measured')
  assert.equal(resolveEffectiveValue(getAdvancedSetting('adaptive_policy'), 'observe', hint).provenance, 'pending')
})
test('stale or disabled acknowledgment never becomes applied via an alias', () => {
  for (const extra of [{ telemetryActive: false }, { runtimeAckSessionId: 'old', activeSessionId: 'new' }]) {
    const report = validateConfiguration({ values: {}, launch: {}, runtimePrefs: prefs, runtimeAck: ack, ...extra })
    assert.equal(report.readback.find(r => r.key === 'adaptive_policy').matches, false)
  }
})
test('incomplete timing still exposes independent current memory pressure, never stale samples', () => {
  const hardware = { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', arch: 'ampere', vramBytes: 6 * 2 ** 30, logicalCores: 12 }
  const evidence = { windowKind: 'disjoint', timingIncomplete: true, adapterVramUsedMb: 5269, adapterVramBudgetMb: 5233, ramFreeMinMb: 573 }
  const run = telemetry => buildAdvisorRecommendation(hardware, {}, { console: 'series-s', resolution: '1920x1080' }, null, { telemetry })
  const current = run(evidence)
  assert.ok(current.measuredFindings.some(s => s.includes('5269 MiB')))
  assert.ok(current.measuredFindings.some(s => s.includes('573 MiB')))
  for (const extra of [{ isStale: true }, { sameSession: false }, { duplicateWindow: true }]) {
    assert.ok(!run({ ...evidence, ...extra }).measuredFindings.some(s => s.includes('5269 MiB') || s.includes('573 MiB')))
  }
})

test('unknown streaming counters and active XeSS are never misrepresented', async () => {
  const { streamingStatus, frameGenerationStatus } = await import('../src/exjin/telemetry-evidence.ts')
  assert.match(streamingStatus(null, null, 0), /unverified/)
  assert.match(streamingStatus(0, 0, 0), /No reported/)
  assert.match(streamingStatus(1, null, null), /Active pressure/)
  assert.match(frameGenerationStatus('', 1, true), /XeSS active/)
  assert.match(frameGenerationStatus('unknown', 1, true), /multiplier unverified/)
  assert.equal(frameGenerationStatus('xess', 2, true), 'xess 2×')
  assert.equal(frameGenerationStatus('none', 1, false), 'Off')
})

test('percentage readback only normalizes documented scale/density contracts', async () => {
  const { runtimeValuesMatch } = await import('../src/exjin/settings-readback.ts')
  for (const key of ['draw_scale', 'crowd_density', 'traffic_density']) {
    assert.equal(runtimeValuesMatch(key, '0.70', '70%'), true)
    assert.equal(runtimeValuesMatch(key, '0.10', '10%'), true)
    assert.equal(runtimeValuesMatch(key, '0.60', '70%'), false)
  }
  assert.equal(runtimeValuesMatch('frame_generation', '0.70', '70%'), false)
  const report = validateConfiguration({ values: { draw_scale: '70%' }, launch: {},
    runtimeAck: { draw_scale: { value: '0.70', state: 'written' } } })
  assert.equal(report.readback.find(r => r.key === 'draw_scale').matches, false)
})
test('timestamp overflow recommends low-overhead matched testing, not quality reduction', () => {
  const hardware = { gpu: 'NVIDIA GeForce RTX 3050 6GB Laptop GPU', arch: 'ampere', vramBytes: 6 * 2 ** 30, logicalCores: 12 }
  const evidence = { timingIncomplete: true, windowKind: 'disjoint', gpuExecMode: 'list_span_approx', gpuExecOverflowDrops: 19028, gpuExecOutOfWindowSpans: 15 }
  const run = telemetry => buildAdvisorRecommendation(hardware, {}, { console: 'series-s', resolution: '1920x1080' }, null, { telemetry })
  assert.ok(run(evidence).pacingRecommendations.some(s => /keep Pulse telemetry On but turn GPU execution timestamps Off/i.test(s)))
  assert.ok(!run({ ...evidence, isStale: true }).pacingRecommendations.some(s => /keep Pulse telemetry On but turn GPU execution timestamps Off/i.test(s)))
  assert.ok(!run({ ...evidence, gpuExecMode: 'disabled' }).pacingRecommendations.some(s => /keep Pulse telemetry On but turn GPU execution timestamps Off/i.test(s)))
})

test('ordinary telemetry defaults to no GPU query instrumentation, explicit preferences survive', () => {
  assert.equal(defaultAdvancedPrefs().gpuTimestamps, false)
  assert.equal(getAdvancedSetting('gpu_timestamps').defaultValue, 'off')
  assert.equal(buildNextPrefs({}, 'telemetry_enabled', 'on').gpuTimestamps, false)
  assert.equal(buildNextPrefs({gpuTimestamps: true}, 'telemetry_enabled', 'on').gpuTimestamps, true)
  const rows = validateConfiguration({values: {}, launch: {}, runtimePrefs: {telemetryEnabled: true}}).readback
  assert.equal(rows.find(r => r.key === 'gpu_timestamps').saved, 'off')
})
test('environment limitations are explicit rather than equating clock hold with world freeze', () => {
  const control = getAdvancedSetting('env_time_freeze')
  assert.match(control.purpose, /Does not freeze traffic/)
  const report = validateConfiguration({values: {}, launch: {}, runtimePrefs: {timeFreeze: true}})
  assert.ok(report.findings.some(f => f.id === 'environment-visual-unverified'))
})

test('custom clock readback preserves thousandths and never treats midnight overflow as a match', async () => {
  const { runtimeValuesMatch } = await import('../src/exjin/settings-readback.ts')
  const next = buildNextPrefs({timeMode: 'custom'}, 'env_time_hour', '23.999')
  assert.equal(next.timeHour, 23.999)
  assert.equal(runtimeValuesMatch('env_time_hour', '23.999', '23.999'), true)
  assert.equal(runtimeValuesMatch('env_time_hour', '24.00', '23.999'), false)
  assert.equal(runtimeValuesMatch('env_time_hour', '12.001', '12.002'), false)
  const report = validateConfiguration({
    values: {}, launch: {}, runtimePrefs: {...prefs, timeMode: 'custom', timeHour: 23.999},
    runtimeAck: {env_time_hour: {value: '23.999', state: 'written'}},
  })
  const row = report.readback.find(r => r.key === 'env_time_hour')
  assert.equal(row.saved, '23.999')
  // Written is not proof that the rendered scene matches the requested time.
  assert.equal(row.matches, false)
})
