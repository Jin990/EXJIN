// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Dedicated sidebar page: Advanced Test Settings.
// Houses all verified experimental runtime preferences migrated cleanly out of
// EXJIN Control Center, plus honest status views for awaiting lighting/weather/time
// runtime contracts and a context-sensitive right-side inspector under the VRAM summary.

import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from '../confirm'
import { openControlCenter } from '../control-center'
import {
  ADVANCED_CATEGORIES,
  ADVANCED_SETTINGS_SCHEMA,
  type AdvancedCategoryId,
  type ExjinRuntimePrefsShape,
  type TelemetryEffectiveHint,
  buildNextPrefs,
  countModifiedAdvancedSettings,
  defaultAdvancedPrefs,
  getAdvancedSetting,
  resolveRequestedValue,
  validateAdvancedSettingValue,
} from '../exjin/advanced-settings-schema'
import {
  renderAdvancedSettingRow,
  renderContextInspector,
  wireSegmentedKeyboard,
} from '../exjin/control-renderer'
import { setNotice } from '../feedback'
import { el, isBusyProcess } from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { type Page } from '../views'

type TelemetryMemSnippet = {
  isStale?: boolean
  latest?: {
    advisoryMode?: string | null
    framePacingMode?: string | null
    framePacingEffective?: string | null
    flowOwner?: string | null
    flowDeadlineMs?: number | null
    flowSpikeActive?: boolean | null
    windowKind?: string | null
    phase?: string | null
    windowPhase?: string | null
    adapterVramUsedMb?: number | null
    adapterVramBudgetMb?: number | null
    adapterVramDedicatedMb?: number | null
    vramPeakMb?: number | null
    vramBudgetMinMb?: number | null
    titlePoolUsedMb?: number | null
    titlePoolBudgetMb?: number | null
    sharedGpuMemMb?: number | null
    ramFreeMinMb?: number | null
    commitFreeMinMb?: number | null
  } | null
}

let activeCategory: AdvancedCategoryId | 'all' = 'all'
let searchQuery = ''
let runtimePrefs: ExjinRuntimePrefsShape = defaultAdvancedPrefs()
let prefsLoaded = false
let telemetryHint: TelemetryMemSnippet | null = null
let inspectedSettingId: string | null = 'frame_pacing_mode'
let inspectedOptionValue: string | null = null
let statusMessage = ''
let errorMessage = ''

function fmtGiB(bytes: number | null | undefined): string {
  if (!bytes || !Number.isFinite(bytes) || bytes <= 0) return 'Unknown'
  return `${(bytes / (1024 ** 3)).toFixed(1)} GB`
}

function renderMemorySummaryCard(): string {
  const hw = state.hardware
  const lat = telemetryHint?.latest
  const dxgiUsed = lat?.adapterVramUsedMb
  const dxgiBudget = lat?.adapterVramBudgetMb
  const dxgiDed = lat?.adapterVramDedicatedMb
  const physText = dxgiDed != null
    ? `${(dxgiDed / 1024).toFixed(1)} GB`
    : fmtGiB(hw?.vramBytes)

  let barPct = 0
  let usageLabel = `Dedicated: ${physText}`
  let tagHtml = '<span class="adv-pill pending">Hardware</span>'
  if (dxgiUsed != null && dxgiBudget != null && dxgiBudget > 0) {
    barPct = Math.max(0, Math.min(100, Math.round((dxgiUsed / dxgiBudget) * 100)))
    usageLabel = `${(dxgiUsed / 1024).toFixed(2)} / ${(dxgiBudget / 1024).toFixed(2)} GB`
    tagHtml = telemetryHint?.isStale
      ? '<span class="adv-pill pending">DXGI · Historical</span>'
      : '<span class="adv-pill live">DXGI · Measured</span>'
  } else if (lat?.titlePoolUsedMb != null || lat?.vramPeakMb != null) {
    const poolUsed = lat.titlePoolUsedMb ?? lat.vramPeakMb!
    const poolBudget = lat.titlePoolBudgetMb ?? lat.vramBudgetMinMb
    barPct = poolBudget && poolBudget > 0
      ? Math.max(0, Math.min(100, Math.round((poolUsed / poolBudget) * 100)))
      : 0
    usageLabel = `Pool ${(poolUsed / 1024).toFixed(2)}${poolBudget ? ` / ${(poolBudget / 1024).toFixed(2)}` : ''} GB`
    tagHtml = '<span class="adv-pill pending">Title pool</span>'
  }

  return `
    <section class="adv-vram-card" aria-label="VRAM and memory budget summary">
      <div class="adv-vram-head">
        <strong>VRAM &amp; Memory</strong>
        ${tagHtml}
      </div>
      <div class="adv-vram-val">${esc(usageLabel)}</div>
      <div class="adv-vram-track" role="presentation">
        <div class="adv-vram-fill${barPct >= 90 ? ' warn' : ''}" style="width:${barPct}%"></div>
      </div>
      <div class="adv-vram-meta">
        <span>Physical: <b>${esc(physText)}</b></span>
        <span>Shared: <b>${lat?.sharedGpuMemMb != null ? `${lat.sharedGpuMemMb} MiB` : 'Unavailable'}</b></span>
        <span>RAM free: <b>${lat?.ramFreeMinMb != null ? `${lat.ramFreeMinMb} MiB` : 'Unavailable'}</b></span>
      </div>
    </section>`
}

function buildEffectiveHint(): TelemetryEffectiveHint | null {
  if (!telemetryHint?.latest) return null
  return {
    advisoryMode: telemetryHint.latest.advisoryMode,
    framePacingMode: telemetryHint.latest.framePacingMode,
    framePacingEffective: telemetryHint.latest.framePacingEffective,
    flowOwner: telemetryHint.latest.flowOwner,
    flowDeadlineMs: telemetryHint.latest.flowDeadlineMs,
    flowSpikeActive: telemetryHint.latest.flowSpikeActive,
    windowKind: telemetryHint.latest.windowKind,
    phase: telemetryHint.latest.phase ?? telemetryHint.latest.windowPhase,
    isStale: telemetryHint.isStale,
  }
}

function filteredSettings() {
  const q = searchQuery.trim().toLowerCase()
  return ADVANCED_SETTINGS_SCHEMA.filter(s => {
    if (activeCategory !== 'all' && s.category !== activeCategory) return false
    if (!q) return true
    return s.heading.toLowerCase().includes(q)
      || s.purpose.toLowerCase().includes(q)
      || (s.runtimeKey ?? '').toLowerCase().includes(q)
      || s.options.some(o => o.optionName.toLowerCase().includes(q) || o.explanation.toLowerCase().includes(q))
  })
}

function renderInspectorHtml(): string {
  const def = inspectedSettingId ? getAdvancedSetting(inspectedSettingId) : undefined
  const req = def ? resolveRequestedValue(def, runtimePrefs, state.values) : ''
  return renderContextInspector(def, inspectedOptionValue, req, buildEffectiveHint())
}

function updateInspectorOnly(): void {
  const host = el('adv-context-inspector')
  if (host) host.innerHTML = renderInspectorHtml()
}

function renderPageHtml(): string {
  const busy = isBusyProcess()
  const modifiedCount = countModifiedAdvancedSettings(runtimePrefs, state.values)
  const items = filteredSettings()
  const groups = ADVANCED_CATEGORIES
    .map(cat => ({
      cat,
      settings: items.filter(s => s.category === cat.id),
    }))
    .filter(g => g.settings.length > 0)

  return `
    <div class="adv-page">
      <div class="adv-main">
        <header class="adv-header">
          <div>
            <h2 class="adv-title">Advanced Test Settings</h2>
            <p class="adv-subtitle">Runtime-backed experimental tuning, telemetry capture, and verified status for upcoming lighting, weather, and time controls. Safe defaults never alter graphics presets.</p>
          </div>
          <div class="adv-header-actions">
            <button type="button" class="btn sm ghost" id="adv-open-cc-btn">Open Diagnostics</button>
            <button type="button" class="btn sm" id="adv-restore-defaults-btn" ${busy || modifiedCount === 0 ? 'disabled' : ''}>Restore Defaults${modifiedCount > 0 ? ` (${modifiedCount})` : ''}</button>
          </div>
        </header>

        <div class="adv-toolbar">
          <div class="adv-cat-bar" role="tablist" aria-label="Advanced setting categories">
            <button type="button" role="tab" class="adv-cat-pill${activeCategory === 'all' ? ' is-active' : ''}"
              aria-selected="${activeCategory === 'all'}" data-adv-cat="all">All</button>
            ${ADVANCED_CATEGORIES.map(c => `
              <button type="button" role="tab" class="adv-cat-pill${activeCategory === c.id ? ' is-active' : ''}"
                aria-selected="${activeCategory === c.id}" data-adv-cat="${c.id}">${esc(c.heading)}</button>`).join('')}
          </div>
          <input type="search" class="input adv-search" id="adv-search-input"
            placeholder="Filter advanced settings…" value="${esc(searchQuery)}"
            aria-label="Filter advanced settings">
        </div>

        ${errorMessage ? `<div class="cc-banner error" role="alert">${esc(errorMessage)}</div>` : ''}
        ${statusMessage ? `<div class="cc-banner ok" role="status">${esc(statusMessage)}</div>` : ''}
        ${busy ? `<div class="cc-banner warn" role="status">Game or preparation is running — changes are temporarily paused.</div>` : ''}

        <div class="adv-groups" id="adv-groups-host">
          ${groups.length ? groups.map(({ cat, settings }) => `
            <section class="adv-group" aria-labelledby="adv-cat-${cat.id}">
              <div class="adv-group-head">
                <h3 id="adv-cat-${cat.id}">${esc(cat.heading)}</h3>
                <p>${esc(cat.summary)}</p>
              </div>
              <div class="adv-group-rows">
                ${settings.map(s => {
                  const req = resolveRequestedValue(s, runtimePrefs, state.values)
                  const modified = s.storage !== 'unsupported' && req !== s.defaultValue
                  return renderAdvancedSettingRow(s, req, buildEffectiveHint(), busy, modified)
                }).join('')}
              </div>
              ${cat.id === 'shaders_pipelines' ? `
                <div class="adv-inline-link">
                  <span>Inspect shader, pipeline, and streaming cache health or perform selective cleanup:</span>
                  <button type="button" class="btn sm ghost" data-adv-open-cc-tab="caches">Open Cache Center</button>
                </div>` : ''}
            </section>`).join('') : `<div class="cc-empty">No advanced settings match "${esc(searchQuery)}".</div>`}
        </div>
      </div>

      <aside class="adv-aside" aria-label="Memory summary and setting details">
        ${renderMemorySummaryCard()}
        <div id="adv-context-inspector">${renderInspectorHtml()}</div>
      </aside>
    </div>`
}

async function applySettingChange(settingId: string, rawValue: string): Promise<void> {
  errorMessage = ''
  statusMessage = ''
  const def = getAdvancedSetting(settingId)
  if (!def) return
  const check = validateAdvancedSettingValue(settingId, rawValue)
  if (!check.ok) {
    errorMessage = check.error
    paintAdvancedPage()
    return
  }
  const value = check.value
  try {
    if (def.storage === 'prefs') {
      const next = buildNextPrefs(runtimePrefs, settingId, value)
      const saved = await invoke<ExjinRuntimePrefsShape>('exjin_set_runtime_prefs', { prefs: next })
      runtimePrefs = saved
      statusMessage = `Saved ${def.heading}: ${value}. Applies on next game launch.`
    } else if (def.storage === 'ini' && def.storageKey) {
      const prev = state.values[def.storageKey]
      try {
        await invoke('save_settings', { config: state.config, changes: { [def.storageKey]: value } })
        state.values[def.storageKey] = value
        statusMessage = `Saved ${def.heading}: ${value} (applies live).`
      } catch (err) {
        if (prev === undefined) delete state.values[def.storageKey]
        else state.values[def.storageKey] = prev
        throw err
      }
    }
    inspectedSettingId = settingId
    inspectedOptionValue = value
  } catch (err) {
    errorMessage = String(err)
    setNotice(`Could not save ${def.heading}: ${errorMessage}`, true)
  }
  paintAdvancedPage()
}

async function handleRestoreDefaults(): Promise<void> {
  const confirmed = await confirmAction(
    'Restore Advanced Test Settings defaults?',
    '<p>This resets experimental runtime preferences (Pulse telemetry, adaptive policy, PC buffer heap, command-list translation, frame pacing mode, report interval) plus live <code>frame_pacing</code> and <code>lens_flares_screen_res_div_exponent</code> back to their safe defaults.</p><p>Your graphics presets, profiles, saves, game paths, and shader caches are not affected.</p>',
    'Restore Defaults',
  )
  if (!confirmed) return
  errorMessage = ''
  statusMessage = ''
  try {
    const saved = await invoke<ExjinRuntimePrefsShape>('exjin_set_runtime_prefs', { prefs: defaultAdvancedPrefs() })
    runtimePrefs = saved
    await invoke('save_settings', {
      config: state.config,
      changes: {
        frame_pacing: 'default',
        lens_flares_screen_res_div_exponent: 'default',
      },
    })
    state.values.frame_pacing = 'default'
    state.values.lens_flares_screen_res_div_exponent = 'default'
    statusMessage = 'Restored all Advanced Test Settings to safe defaults.'
    setNotice(statusMessage)
  } catch (err) {
    errorMessage = String(err)
    setNotice(`Restore failed: ${errorMessage}`, true)
  }
  paintAdvancedPage()
}

function wireAdvancedPage(): void {
  const pane = el('pane')
  if (!pane) return
  const root = pane.querySelector('.adv-page')
  if (!root) return

  wireSegmentedKeyboard(root)

  // Category filter pills
  root.querySelectorAll<HTMLButtonElement>('[data-adv-cat]').forEach(btn => {
    btn.addEventListener('click', () => {
      activeCategory = (btn.dataset.advCat as AdvancedCategoryId | 'all') || 'all'
      paintAdvancedPage()
    })
  })

  // Live search input
  const search = root.querySelector<HTMLInputElement>('#adv-search-input')
  if (search) {
    search.addEventListener('input', () => {
      searchQuery = search.value
      const pos = search.selectionStart ?? search.value.length
      paintAdvancedPage()
      const ref = el<HTMLInputElement>('adv-search-input')
      if (ref) {
        ref.focus({ preventScroll: true })
        try { ref.setSelectionRange(pos, pos) } catch { /* noop */ }
      }
    })
  }

  // Segmented / switch option buttons (click applies; hover/focus ONLY inspects!)
  root.querySelectorAll<HTMLButtonElement>('[data-adv-setting][data-adv-value]').forEach(btn => {
    btn.addEventListener('click', () => {
      const id = btn.dataset.advSetting!
      const val = btn.dataset.advValue!
      void applySettingChange(id, val)
    })
  })

  // Themed select dropdowns
  root.querySelectorAll<HTMLSelectElement>('[data-adv-select]').forEach(sel => {
    sel.addEventListener('change', () => {
      void applySettingChange(sel.dataset.advSelect!, sel.value)
    })
  })

  // Custom frame-window numeric input
  root.querySelectorAll<HTMLInputElement>('[data-adv-number]').forEach(input => {
    input.addEventListener('change', () => {
      void applySettingChange(input.dataset.advNumber!, input.value)
    })
  })

  // Hover & keyboard focus ONLY update context-sensitive info panel — NEVER apply!
  const handleInspect = (event: Event) => {
    const target = (event.target as HTMLElement | null)?.closest<HTMLElement>('[data-adv-inspect-setting]')
    if (!target) return
    const sid = target.dataset.advInspectSetting ?? null
    const opt = target.dataset.advInspectOption ?? null
    if (sid !== inspectedSettingId || (opt !== null && opt !== inspectedOptionValue)) {
      inspectedSettingId = sid
      inspectedOptionValue = opt
      updateInspectorOnly()
    }
  }
  root.addEventListener('mouseover', handleInspect)
  root.addEventListener('focusin', handleInspect)

  // Quick navigation links
  root.querySelector('#adv-open-cc-btn')?.addEventListener('click', () => openControlCenter('telemetry'))
  root.querySelectorAll<HTMLButtonElement>('[data-adv-open-cc-tab]').forEach(btn => {
    btn.addEventListener('click', () => {
      const tab = (btn.dataset.advOpenCcTab as 'advisor' | 'telemetry' | 'validator' | 'caches' | 'mods' | 'updates') || 'caches'
      openControlCenter(tab)
    })
  })
  root.querySelector('#adv-restore-defaults-btn')?.addEventListener('click', () => {
    void handleRestoreDefaults()
  })
}

function paintAdvancedPage(): void {
  const pane = el('pane')
  if (!pane || state.tab !== 'AdvancedTest') return
  pane.innerHTML = renderPageHtml()
  wireAdvancedPage()
}

export async function refreshAdvancedTestState(): Promise<void> {
  try {
    const [prefs, tel] = await Promise.all([
      invoke<ExjinRuntimePrefsShape>('exjin_get_runtime_prefs'),
      invoke<TelemetryMemSnippet>('exjin_read_session_telemetry').catch(() => null),
    ])
    runtimePrefs = prefs
    prefsLoaded = true
    if (tel) telemetryHint = tel
  } catch (err) {
    errorMessage = String(err)
  }
  paintAdvancedPage()
}

export const advancedTestPage: Page = {
  render(): string {
    return renderPageHtml()
  },
  mounted(): void {
    wireAdvancedPage()
    void refreshAdvancedTestState()
  },
  update(): void {
    if (!prefsLoaded) void refreshAdvancedTestState()
    else paintAdvancedPage()
  },
}

export function __resetAdvancedTestForTests(): void {
  activeCategory = 'all'
  searchQuery = ''
  runtimePrefs = defaultAdvancedPrefs()
  prefsLoaded = false
  telemetryHint = null
  inspectedSettingId = 'frame_pacing_mode'
  inspectedOptionValue = null
  statusMessage = ''
  errorMessage = ''
}
