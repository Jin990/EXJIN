import assert from 'node:assert/strict'
import { runInNewContext } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const funcs = statements.filter(node => ts.isFunctionDeclaration(node) &&
  ['renderBrandWordmark', 'vramStatusLabel', 'ramSummary', 'updateStatusCopy', 'renderDashboard', 'updateDashboard'].includes(node.name?.text))
assert.equal(funcs.length, 6)
const script = launcherScript('const dashboardMarkup = new WeakMap()\n' + funcs.map(node => node.getText()).join('\n'))
function fixture() {
  const pane = { querySelector: () => ({}) }
  const s = {
    boot: { appVersion: '0.1.8', platform: { updateMode: 'automatic' } },
    config: { launch: { console: 'series-s', resolution: '1920x1080' }, theme: { preset: 'Crimson Glass' } },
    values: { draw_scale: '0.6', crowd_density: '0.25', traffic_density: '25%', upscaler: 'dlss' },
    hardwarePending: false, settingsLoaded: true, setupChecks: [], shaderStats: {},
    hardware: { gpu: 'RTX 3050 Laptop', vramBytes: 6442450944, logicalCores: 12 },
    t: (message, ...args) => message.replace(/\{(\d+)\}/g, (_, i) => args[i] ?? ''),
    tx: (message, ...args) => message.replace(/\{(\d+)\}/g, (_, i) => args[i] ?? ''),
    esc: String, icons: {}, compactGpuName: String, formatBytes: () => '6 GB', activeConsoleProfile: () => 'series-s',
    consoleField: { choices: [['series-s', 'Series S']] }, formatChoiceLabel: String, outputSize: () => '1920x1080',
    isNvidiaGpu: () => true, settingValue: key => s.values[key] ?? 'default', defaultUpscalerMode: () => 'balanced',
    displayChoice: () => 'balanced', graphicsPresets: () => [], matchesPreset: () => false,
    formatSliderReadout: (_, value) => ({ text: value }), currentFit: () => ({ budget_gb: 5, estimated_gb: 4.5, total_vram_gb: 6, verdict: 'fits' }),
    getLanguage: () => 'en', shadersReady: () => false, selectedRuntimes: () => ({ recommended: [], pending: [] }),
    firstRunReady: () => true, detectActivePreset: theme => theme.preset, getPreset: name => ({ name }),
    hasCustomTokenOverrides: () => false, resolveEffectiveTokens: () => ({ bg: '#000000', surface: '#222222', accent: '#ffffff', fg: '#ffffff' }),
    el: () => pane, renders: [], replaceContent: (_, html) => s.renders.push(html),
  }
  runInNewContext(script, s)
  return s
}

test('dashboard shows percentages, no guessed OS, one dock Play action, and current build', () => {
  const s = fixture()
  const html = s.renderDashboard()
  assert.match(html, /60%/)
  assert.equal((html.match(/25%/g) ?? []).length, 2)
  assert.match(html, />Fits</)
  assert.match(html, /v0\.1\.8/)
  assert.match(html, /Not reported/)
  assert.doesNotMatch(html, /data-action="topbar-launch"|Windows/)
  s.settingsLoaded = false
  assert.doesNotMatch(s.renderDashboard(), /60%|25%/)
})

test('dashboard refreshes a changed theme or live check exactly once', () => {
  const s = fixture()
  s.updateDashboard(); s.updateDashboard()
  assert.equal(s.renders.length, 1)
  s.config.theme.preset = 'Arctic Blue'
  s.updateDashboard()
  assert.match(s.renders.at(-1), /Arctic Blue/)
  assert.equal(s.renders.length, 2)
  s.updateChecking = true
  s.updateDashboard()
  assert.match(s.renders.at(-1), /Checking…/)
})

test('manual Linux update provides a release link and a failed Windows check cannot report up-to-date', () => {
  const s = fixture()
  s.boot.platform.updateMode = 'manual'
  assert.match(s.renderDashboard(), /data-action="open-link" data-link="releases"/)
  s.boot.platform.updateMode = 'automatic'
  s.updateInfo = { currentVersion: '0.1.8', latestVersion: '0.1.9', updateAvailable: true }
  s.updateCheckError = 'Network failed'
  const html = s.renderDashboard()
  assert.match(html, /Network failed/)
  assert.match(html, /data-action="check-update"/)
  assert.doesNotMatch(html, /Up to date|Review update/)
})
