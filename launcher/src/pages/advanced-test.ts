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
import { saveConfig, saveTitleSettingsBatch } from '../persistence'
import { el, isBusyProcess } from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { type Page } from '../views'

type TelemetryMemSnippet = {
  hasSession?: boolean
  windowCount?: number
  isStale?: boolean
  telemetryActive?: boolean | null
  policyMode?: string | null
  activeBuildFingerprint?: string | null
  activeSessionId?: string | null
  latestSettingsAck?: Record<string, { value: string; state: string; raw?: string }> | null
  latestSettingsAckSeq?: number | null
  latest?: {
    advisoryMode?: string | null
    policyMode?: string | null
    telemetryActive?: boolean | null
    buildFingerprint?: string | null
    sessionId?: string | null
    settingsAck?: Record<string, { value: string; state: string; raw?: string }> | null
    settingsAckSeq?: number | null
    ackOutOfOrder?: boolean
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
let prefsLoading = false
let savingAdvanced = false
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
  if (!telemetryHint) return null
  const lat = telemetryHint.latest
  return {
    advisoryMode: lat?.advisoryMode,
    policyMode: telemetryHint.policyMode ?? lat?.policyMode,
    telemetryActive: telemetryHint.telemetryActive ?? lat?.telemetryActive,
    buildFingerprint: telemetryHint.activeBuildFingerprint ?? lat?.buildFingerprint,
    sessionId: telemetryHint.activeSessionId ?? lat?.sessionId,
    settingsAck: telemetryHint.latestSettingsAck ?? lat?.settingsAck ?? null,
    settingsAckSeq: telemetryHint.latestSettingsAckSeq ?? lat?.settingsAckSeq ?? null,
    ackOutOfOrder: lat?.ackOutOfOrder,
    framePacingMode: lat?.framePacingMode,
    framePacingEffective: lat?.framePacingEffective,
    flowOwner: lat?.flowOwner,
    flowDeadlineMs: lat?.flowDeadlineMs,
    flowSpikeActive: lat?.flowSpikeActive,
    windowKind: lat?.windowKind,
    phase: lat?.phase ?? lat?.windowPhase,
    isStale: telemetryHint.isStale,
    hasSession: telemetryHint.hasSession ?? !!lat,
    windowCount: telemetryHint.windowCount ?? (lat ? 1 : 0),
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
  return renderContextInspector(def, inspectedOptionValue, req, buildEffectiveHint(), runtimePrefs)
}

function updateInspectorOnly(): void {
  const host = el('adv-context-inspector')
  if (host) host.innerHTML = renderInspectorHtml()
}

function renderPageHtml(): string {
  const busy = isBusyProcess() || !prefsLoaded || prefsLoading || savingAdvanced || state.savingCount > 0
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
        ${busy ? `<div class="cc-banner warn" role="status">${isBusyProcess() ? 'Game or preparation is running — changes are temporarily paused.' : prefsLoading ? 'Loading saved preferences — changes are temporarily paused.' : !prefsLoaded ? 'Saved preferences unavailable. Reload before editing.' : 'Saving settings…'}</div>` : ''}

        ${!prefsLoaded && !prefsLoading ? '<button type="button" class="btn sm" id="adv-retry-prefs">Reload saved preferences</button>' : ''}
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
                  return renderAdvancedSettingRow(s, req, buildEffectiveHint(), busy, modified, runtimePrefs)
                }).join('')}
              </div>
              ${cat.id === 'weather_time' ? `
                <div class="cc-banner ${state.config.launch.weatherFix ? 'ok' : 'warn'}" role="status" style="margin-top:10px">
                  ${state.config.launch.weatherFix
                    ? 'Save/load isolation active (<code>LARP_WEATHER_FIX=1</code>). Build <code>1.0.2.1</code> supports live weather/time edits inside F10.'
                    : 'Weather &amp; time overrides require <strong>Weather fix</strong> (<code>LARP_WEATHER_FIX=1</code>) so saves stay isolated. Without it, the runtime reports <code>Unsupported</code>.'}
                </div>
                <div class="adv-inline-link">
                  <span>Quick actions for weather &amp; time:</span>
                  <div class="cc-btn-row">
                    ${!state.config.launch.weatherFix ? `<button type="button" class="btn sm primary" id="adv-enable-weather-fix-btn" ${busy ? 'disabled' : ''}>Enable Weather fix</button>` : ''}
                    <button type="button" class="btn sm ghost" id="adv-reset-env-btn" ${busy ? 'disabled' : ''}>Restore original weather &amp; time</button>
                  </div>
                </div>` : ''}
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

function canEditAdvanced(): boolean {
  return prefsLoaded && !prefsLoading && !savingAdvanced && state.savingCount === 0 && !isBusyProcess()
}

async function applySettingChange(settingId: string, rawValue: string): Promise<void> {
  if (!canEditAdvanced()) return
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
  savingAdvanced = true
  paintAdvancedPage()
  try {
    if (def.storage === 'prefs') {
      const next = buildNextPrefs(runtimePrefs, settingId, value)
      const saved = await invoke<ExjinRuntimePrefsShape>('exjin_set_runtime_prefs', { prefs: next })
      runtimePrefs = saved
      if (settingId === 'telemetry_enabled' && value === 'off' && saved.adaptivePolicy !== 'off') {
        statusMessage = `Saved ${def.heading}: off. On next launch, EXJIN_TELEMETRY=0 suppresses telemetry logs and GPU timestamps while EXJIN_MODE=${saved.adaptivePolicy} continues running.`
      } else {
        statusMessage = `Saved ${def.heading}: ${value}. Applies on next game launch.`
      }
    } else if (def.storage === 'ini' && def.storageKey) {
      await saveTitleSettingsBatch({ [def.storageKey]: value })
      statusMessage = `Saved ${def.heading}: ${value} (awaiting runtime ack).`
    }
    inspectedSettingId = settingId
    inspectedOptionValue = value
  } catch (err) {
    errorMessage = String(err)
    setNotice(`Could not save ${def.heading}: ${errorMessage}`, true)
  } finally {
    savingAdvanced = false
    paintAdvancedPage()
  }
}

async function handleRestoreDefaults(): Promise<void> {
  const confirmed = await confirmAction(
    'Restore Advanced Test Settings defaults?',
    '<p>This resets experimental runtime preferences (Pulse telemetry, GPU timestamps, adaptive policy, PC buffer heap, command-list translation, streaming queue policy, frame pacing mode, report interval, weather mode, time mode/hour/freeze) plus live <code>frame_pacing</code> and <code>lens_flares_screen_res_div_exponent</code> back to their safe defaults.</p><p>Your graphics presets, profiles, saves, game paths, and shader caches are not affected.</p>',
    'Restore Defaults',
  )
  if (!confirmed || !canEditAdvanced()) return
  savingAdvanced = true
  paintAdvancedPage()
  errorMessage = ''
  statusMessage = ''
  try {
    const saved = await invoke<ExjinRuntimePrefsShape>('exjin_set_runtime_prefs', { prefs: defaultAdvancedPrefs() })
    runtimePrefs = saved
    await saveTitleSettingsBatch({
      frame_pacing: 'default',
      lens_flares_screen_res_div_exponent: 'default',
    })
    statusMessage = 'Restored all Advanced Test Settings to safe defaults.'
    setNotice(statusMessage)
  } catch (err) {
    errorMessage = String(err)
    setNotice(`Restore failed: ${errorMessage}`, true)
  } finally {
    savingAdvanced = false
    paintAdvancedPage()
  }
}

function wireAdvancedPage(): void {
  const pane = el('pane')
  if (!pane) return
  const root = pane.querySelector('.adv-page')
  if (!root) return

  wireSegmentedKeyboard(root)
  root.querySelector('#adv-retry-prefs')?.addEventListener('click', () => { void refreshAdvancedTestState() })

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
  root.querySelector('#adv-enable-weather-fix-btn')?.addEventListener('click', () => {
    void (async () => {
      if (!canEditAdvanced()) return
      savingAdvanced = true
      paintAdvancedPage()
      const prev = state.config.launch.weatherFix
      state.config.launch.weatherFix = true
      try {
        await saveConfig('Weather fix')
        statusMessage = 'Enabled Weather fix (LARP_WEATHER_FIX=1) for save/load isolation. Takes effect on next launch.'
        setNotice(statusMessage)
      } catch (err) {
        state.config.launch.weatherFix = prev
        errorMessage = String(err)
        setNotice(`Could not enable Weather fix: ${errorMessage}`, true)
      } finally {
        savingAdvanced = false
        paintAdvancedPage()
      }
    })()
  })
  root.querySelector('#adv-reset-env-btn')?.addEventListener('click', () => {
    void (async () => {
      if (!canEditAdvanced()) return
      savingAdvanced = true
      paintAdvancedPage()
      try {
        const next: ExjinRuntimePrefsShape = {
          ...runtimePrefs,
          weatherMode: 'dynamic',
          timeMode: 'auto',
          timeHour: 12,
          timeFreeze: false,
        }
        const saved = await invoke<ExjinRuntimePrefsShape>('exjin_set_runtime_prefs', { prefs: next })
        runtimePrefs = saved
        statusMessage = 'Restored weather and time defaults (Dynamic / Automatic / Freeze Off). Applies on next launch.'
        setNotice(statusMessage)
      } catch (err) {
        errorMessage = String(err)
        setNotice(`Could not reset weather & time: ${errorMessage}`, true)
      } finally {
        savingAdvanced = false
        paintAdvancedPage()
      }
    })()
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
  if (prefsLoading || savingAdvanced) return
  prefsLoading = true
  errorMessage = ''
  paintAdvancedPage()
  try {
    const [prefs, tel] = await Promise.all([
      invoke<ExjinRuntimePrefsShape>('exjin_get_runtime_prefs'),
      invoke<TelemetryMemSnippet>('exjin_read_session_telemetry').catch(() => null),
    ])
    runtimePrefs = prefs
    prefsLoaded = true
    if (tel) telemetryHint = tel
  } catch (err) {
    prefsLoaded = false
    errorMessage = String(err)
  } finally {
    prefsLoading = false
    paintAdvancedPage()
  }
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
  prefsLoading = false
  savingAdvanced = false
  telemetryHint = null
  inspectedSettingId = 'frame_pacing_mode'
  inspectedOptionValue = null
  statusMessage = ''
  errorMessage = ''
}
