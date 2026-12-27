import { graphicsAdvice } from './optimizer-advice'
import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from './confirm'
import { setNotice } from './feedback'
import { optimizationPlan, optimizationSupported, type OptimizationChange, type OptimizerHardware } from './optimizer-policy'
import { saveConfig } from './persistence'
import { state } from './state'
import { esc } from './ui'
import { views } from './views'

let busy = false
let undo: { profile: string; dataDir: string; exe: string; changes: OptimizationChange[] } | undefined

function blocked(): boolean {
  return state.hardwarePending || !state.settingsLoaded || !state.ready || !!state.coreMismatch ||
    !!state.boot.platform.importPath || !!state.config.linux || state.starting || state.stopping ||
    !!state.process?.active || state.benchmarkActive || state.runtimeBusy || state.runtimeLoading ||
    state.modsBusy || state.updateInstalling || !!state.setupBusy || state.editingProfile ||
    state.savingCount > 0 || !!state.saveError || !!state.cacheEdit || !!state.cacheWrite ||
    !!state.colorSaveTimer || !!state.pendingPaths?.size || Object.keys(state.pendingSettingWrites).length > 0
}

function identity(): string {
  return JSON.stringify([state.config.activeProfile, state.config.paths, state.config.launch, state.values, state.vramObserved])
}

function fmt(value: number | string | boolean | null): string {
  return value === null || value === 0 ? 'Auto' : value === true ? 'On' : value === false ? 'Off' : String(value)
}

const labels = {
  subrenderWorkers: 'Rendering threads',
  lazyPipelines: 'Lazy Pipeline Compilation',
  prepareMode: 'Shader preparation',
}

export function renderOptimizer(): string {
  const disabled = blocked() || busy ? ' disabled' : ''
  return `<div class="callout" role="note"><div class="callout-body">
    <strong>Auto optimization (experimental)</strong>
    <p class="callout-text">Analyze your PC and current profile. Review recommended launch settings and optional graphics trade-offs; graphics are never changed here.</p>
    </div><button type="button" class="btn sm primary" data-action="auto-optimize"${disabled}>Auto optimize</button>
    ${undo ? `<button type="button" class="btn sm" data-action="undo-optimizer"${disabled}>Undo optimization</button>` : ''}
    </div>`
}

export async function runOptimizer(action: 'auto-optimize' | 'undo-optimizer'): Promise<void> {
  if (busy || blocked()) return
  busy = true
  const before = identity()
  try {
    if (action === 'undo-optimizer') {
      const current = undo
      if (!current || current.profile !== state.config.activeProfile || current.dataDir !== state.config.paths.dataDir ||
          current.exe !== state.config.paths.larpExe) return
      const eligible = current.changes.filter(change => state.config.launch[change.key] === change.after)
      if (!eligible.length) {
        setNotice('No untouched optimization changes to restore.', false)
        return
      }
      for (const change of eligible) Object.assign(state.config.launch, { [change.key]: change.before })
      await saveConfig('Undo optimization')
      undo = undefined
      return
    }
    const probe = await invoke<OptimizerHardware>('optimizer_hardware')
    if (blocked() || before !== identity()) return
    const hw = probe.hardware
    // The fresh native probe can recover from a stale startup snapshot (e.g.
    // a GPU that was asleep or an Agility runtime installed after startup).
    // Refresh UI capabilities even if the user cancels; this is not a save.
    state.hardware = hw
    const plan = optimizationPlan(probe, state.config.launch)
    const gib = (bytes: number | null | undefined) => bytes ? (bytes / 2 ** 30).toFixed(1) + ' GiB' : 'Unknown'
    const facts = [hw.gpu ?? 'Unknown GPU', gib(hw.vramBytes) + ' dedicated VRAM',
      hw.logicalCores + ' logical CPU threads', gib(probe.ramBytes) + ' system RAM',
      hw.driverVersion ?? 'Unknown driver', hw.os,
      hw.displayWidth && hw.displayHeight ? hw.displayWidth + ' × ' + hw.displayHeight : 'Unknown display']
    const { fit, result, changes } = graphicsAdvice(probe, state.config, state.values, state.vramObserved)
    if (fit.budget_gb > 0) {
      facts.push(`VRAM estimate ${fit.estimated_gb.toFixed(2)} / ${fit.budget_gb.toFixed(2)} GiB available (${fit.verdict})`)
      if (fit.observed) facts.push(`Matching recorded VRAM peak ${(fit.observed.peakUsedMb / 1024).toFixed(2)} GiB`)
    }
    const summary = `<p>${facts.map(esc).join(' · ')}</p>`
    const supported = optimizationSupported(probe)
    const advice = changes.length
      ? '<h3>Optional graphics trade-offs (not applied)</h3><p>Estimated VRAM ' +
        esc(fit.estimated_gb.toFixed(2)) + ' → ' + esc(result.estimated_gb.toFixed(2)) +
        ' GiB. These are model predictions, not measured FPS or visual quality. You may review these manually in Settings.</p><ul>' +
        changes.map(c => `<li>${esc(state.definitions.get(c.key)?.label ?? c.key)}: ${esc(fmt(c.before))} → ${esc(fmt(c.after))}</li>`).join('') + '</ul>' +
        (result.verdict !== 'fits' ? '<p>Memory or compute pressure may remain even with these trade-offs.</p>' : '')
      : '<p>' + (!supported ? 'Hardware detection is incomplete or unsupported; keep manual settings.'
        : fit.verdict === 'fits' ? 'The current graphics profile fits the model; keep it.'
        : 'No suitable graphics trade-off found without changing console or frame generation. Check the VRAM advisor and measure gameplay.') + '</p>'
    const body = summary + '<h3>Quality-preserving launch adjustments</h3>' +
      (plan.length ? '<p>Experimental starting points; full preparation can increase startup time. No graphics or shader files are modified.</p><ul>' +
        plan.map(c => `<li>${esc(labels[c.key])}: ${esc(fmt(c.before))} → ${esc(fmt(c.after))}</li>`).join('') + '</ul>'
        : supported ? '<p>Your current launch settings already match the hardware-based recommendations. Nothing needs to be changed.</p>'
          : '<p>No launch adjustments recommended while hardware support is uncertain.</p>') +
      advice + '<p>For a reliable comparison, benchmark the same scene with the existing settings and then the candidate; compare real FPS and frame-time spikes, not generated FPS alone.</p>'
    if (!await confirmAction('Review automatic optimization', body, plan.length ? 'Apply launch adjustments' : 'Close')) return
    if (!plan.length) return
    // No stale preview, writes during play, or overwriting an intervening edit.
    const fresh = await invoke<OptimizerHardware>('optimizer_hardware')
    if (blocked() || before !== identity()) {
      setNotice('Hardware or settings changed during preview. Run optimization again.', true)
      return
    }
    state.hardware = fresh.hardware
    if (JSON.stringify(fresh) !== JSON.stringify(probe)) {
      setNotice('Hardware or settings changed during preview. Run optimization again.', true)
      return
    }
    for (const change of plan) Object.assign(state.config.launch, { [change.key]: change.after })
    await saveConfig('Auto optimization')
    undo = { profile: state.config.activeProfile, dataDir: state.config.paths.dataDir, exe: state.config.paths.larpExe, changes: plan }
  } catch (error) {
    setNotice(error, true)
  } finally {
    busy = false
    views.refreshSettingsViewPreservingFocus()
  }
}
