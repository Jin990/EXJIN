import { evaluateConfigFit } from './budget'
import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from './confirm'
import { setNotice } from './feedback'
import { optimizationPlan, type OptimizationChange, type OptimizerHardware } from './optimizer-policy'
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
    state.savingCount > 0 || Object.keys(state.pendingSettingWrites).length > 0
}

function identity(): string {
  return JSON.stringify([state.config.activeProfile, state.config.paths, state.config.launch])
}

function fmt(value: number | string | boolean): string {
  return value === 0 ? 'Auto' : value === true ? 'On' : value === false ? 'Off' : String(value)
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
    <p class="callout-text">Detect your hardware, then review launch-only changes. Your graphics, frame generation, and texture settings stay unchanged.</p>
    </div><button type="button" class="btn sm primary" data-action="auto-optimize"${disabled}>Detect &amp; preview</button>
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
    const plan = optimizationPlan(probe, state.config.launch)
    const hw = probe.hardware
    const gib = (bytes: number | null | undefined) => bytes ? (bytes / 2 ** 30).toFixed(1) + ' GiB' : 'Unknown'
    const facts = [hw.gpu ?? 'Unknown GPU', gib(hw.vramBytes) + ' dedicated VRAM',
      hw.logicalCores + ' logical CPU threads', gib(probe.ramBytes) + ' system RAM',
      hw.driverVersion ?? 'Unknown driver', hw.os,
      hw.displayWidth && hw.displayHeight ? hw.displayWidth + ' × ' + hw.displayHeight : 'Unknown display']
    const fit = evaluateConfigFit(hw, state.config, state.values, state.vramObserved)
    if (fit.budget_gb > 0) {
      facts.push(`VRAM estimate ${fit.estimated_gb.toFixed(2)} / ${fit.budget_gb.toFixed(2)} GiB available (${fit.verdict})`)
      if (fit.observed) facts.push(`Matching recorded VRAM peak ${(fit.observed.peakUsedMb / 1024).toFixed(2)} GiB`)
    }
    const summary = `<p>${facts.map(esc).join(' · ')}</p>`
    if (!plan.length) {
      setNotice(facts.join(' · ') + '. No launch-only changes recommended. Keep your current settings and check the VRAM advisor for memory pressure.', false)
      return
    }
    const body = summary + '<p>These are experimental starting points; full preparation can take longer. No graphics or shader files are modified.</p><ul>'
      + plan.map(c => `<li>${esc(labels[c.key])}: ${esc(fmt(c.before))} → ${esc(fmt(c.after))}</li>`).join('') + '</ul>'
    if (!await confirmAction('Review automatic optimization', body, 'Apply')) return
    // No stale preview, writes during play, or overwriting an intervening edit.
    const fresh = await invoke<OptimizerHardware>('optimizer_hardware')
    if (blocked() || before !== identity() || JSON.stringify(fresh) !== JSON.stringify(probe)) {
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
