import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'
registerHooks({ resolve(specifier, context, next) {
  return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
}})
const { memoryBudgetBar } = await import('../src/exjin/premium-layout.ts')
const { FLARE_RESOLUTION_KEY, LIGHTING_CONTRACT, renderLightingPostProcessingCard } = await import('../src/exjin/lighting-contract.ts')

test('dashboard memory usage and budget marker share the physical capacity scale', () => {
  const bar = memoryBudgetBar(4.7, 5.2, 6)
  assert.ok(Math.abs(bar.usage - 78.3333333) < 1e-6)
  assert.ok(Math.abs(bar.limit - 86.6666667) < 1e-6)
  const over = memoryBudgetBar(6.2, 5.2, 6)
  assert.equal(over.usage, 100)
  assert.ok(over.limit < over.usage)
})

test('memory geometry suppresses missing budgets, keeps percentages finite and bounded', () => {
  assert.deepEqual(memoryBudgetBar(NaN, 0, 6), { usage: 0, limit: 0 })
  assert.deepEqual(memoryBudgetBar(-1, 5, Infinity), { usage: 0, limit: 100 })
})

test('lighting control exposes the known runtime setting, not fake intensity controls', () => {
  const html = renderLightingPostProcessingCard({ [FLARE_RESOLUTION_KEY]: '3' })
  assert.match(html, /<select id="lighting-flare-resolution"/)
  assert.match(html, /<option value="3" selected>/)
  assert.match(html, /Effective: determined by runtime output size/)
  assert.equal((html.match(/<select\b/g) || []).length, 1)
  assert.equal((html.match(/<input\b/g) || []).length, 0)
  assert.ok(LIGHTING_CONTRACT.filter(e => e.runtimeKey !== null).every(e => e.runtimeKey === FLARE_RESOLUTION_KEY))
})

test('lighting card honors busy and unavailable states and escapes unknown values', () => {
  for (const [busy, available] of [[true, true], [false, false]]) {
    const html = renderLightingPostProcessingCard({ [FLARE_RESOLUTION_KEY]: '2' }, busy, available)
    assert.match(html, /<select[^>]* disabled>/)
    assert.match(html, /id="lighting-restore-btn"[^>]* disabled>/)
  }
  const html = renderLightingPostProcessingCard({ [FLARE_RESOLUTION_KEY]: '<script>' })
  assert.match(html, /&lt;script&gt;/)
  assert.doesNotMatch(html, /<script>/)
  assert.match(html, /Unrecognized saved value/)
})

test('Default pacing explains both verified external limiter ownership paths', async () => {
  const { getAdvancedSetting } = await import('../src/exjin/advanced-settings-schema.ts')
  const option = getAdvancedSetting('frame_pacing_mode').options.find(value => value.value === 'default')
  assert.match(option.explanation, /Frame Generation backend or active Reflex limiter/)
})
