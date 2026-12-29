// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN Control Center drawer (Antigravity_FK, v0.1.10).
// Connects the 6 original EXJIN TypeScript modules to the 7 native Rust Tauri
// IPC commands without altering existing navigation tabs, themes, or presets.

import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import {
  applyConfirmedRecommendation,
  buildAdvisorRecommendation,
  formatCacheSize,
  getPortWatchStatus,
  sanitizeReportText,
  validateConfiguration,
} from './exjin'
import { setNotice } from './feedback'
import { el, formatBytes, isBusyProcess, tx } from './render'
import { state } from './state'
import { esc } from './ui'

export type ControlCenterTab = 'advisor' | 'telemetry' | 'validator' | 'caches' | 'mods' | 'updates'

interface SystemAdvisorSnapshot {
  schema: string
  gpuName: string | null
  gpuArch: string
  vendorId: number | null
  driverVersion: string | null
  dedicatedVramBytes: number | null
  sharedGpuMemoryBytes: number | null
  driverReportedBudgetBytes: number | null
  cpu: {
    logicalCores: number
    pCores: number | null
    eCores: number | null
    hybridDetected: boolean
    source: string
  }
  memory: {
    ramTotalBytes: number | null
    ramAvailableBytes: number | null
    commitTotalBytes: number | null
    commitUsedBytes: number | null
    commitPressurePct: number | null
  }
  cacheStorage: { path: string; totalBytes: number | null; freeBytes: number | null } | null
  gameStorage: { path: string; totalBytes: number | null; freeBytes: number | null } | null
  tierHint: string
  evidence: string
}

interface TelemetryWindow {
  schema: string
  frames: number
  realFps: number
  generatedFps: number | null
  p50Ms: number
  p95Ms: number
  p99Ms: number
  maxMs: number
  jitterMs: number
  stalls50: number
  stalls100: number
  stalls250: number
  thinInlineMs: number
  thinSleepMs: number
  thinCloseMs: number
  gpuWaitMs: number
  presentMs: number
  residencyMs: number
  vramPeakMb: number | null
  vramBudgetMinMb: number | null
  fgMemoryOverheadMb: number | null
  sharedGpuMemMb: number | null
  ramFreeMinMb: number | null
  pressureMax: number
  raises: number
  recoveries: number
  bottleneck: string
  advisoryMode: string | null
}

interface SessionTelemetrySnapshot {
  schema: string
  available: boolean
  sourceFile: string | null
  windowCount: number
  latest: TelemetryWindow | null
  recent: TelemetryWindow[]
  note: string
}

interface CacheBucketInfo {
  id: string
  label: string
  category: string
  path: string
  bytes: number
  fileCount: number
  compatibleWithCurrentBuild: boolean
  protection: 'protected' | 'rebuildable' | 'temporary'
  obsoleteHint: string | null
}

interface CacheScanReport {
  root: string
  exists: boolean
  totalBytes: number
  shaderBytes: number
  pipelineBytes: number
  streamingBytes: number
  temporaryBytes: number
  protectedBytes: number
  reclaimableTempBytes: number
  skippedLinks: number
  buckets: CacheBucketInfo[]
}

interface CacheCleanResult {
  deletedBuckets: string[]
  skippedProtected: string[]
  reclaimedBytes: number
  deletedFiles: number
  errors: string[]
}

interface UpdatePolicySnapshot {
  officialRepository: string
  releasePage: string
  allowedCdnHosts: string[]
  maxRedirectHops: number
  maxReleaseBytes: number
  betaRequiresOptIn: boolean
  checksumRequired: boolean
  attestationPrefix: string
  preservedPaths: string[]
}

interface LocalModImportResult {
  installedPath: string
  fileName: string
  sizeBytes: number
  sha256: string
  executable: boolean
  autoExecuted: boolean
  conflictOverwritten: boolean
}

let activeTab: ControlCenterTab = 'advisor'
let snapshot: SystemAdvisorSnapshot | null = null
let telemetrySnap: SessionTelemetrySnapshot | null = null
let cacheReport: CacheScanReport | null = null
let policySnap: UpdatePolicySnapshot | null = null
let loading = false
let lastError = ''
let statusLine = ''
let selectedBuckets = new Set<string>()
let cleanConfirmed = false
let allowCompatibleDelete = false
let modPath = ''
let modExpectedHash = ''
let modConsent = false
let modOverwrite = false
let betaOptInNotice = false

function na(value: string | null | undefined): string {
  return value && value.trim() ? esc(value) : '<span class="cc-na">Unavailable</span>'
}

function bytesOrNa(bytes: number | null | undefined): string {
  return bytes != null && bytes >= 0 ? esc(formatBytes(bytes)) : '<span class="cc-na">Unavailable</span>'
}

function metricRow(label: string, valueHtml: string): string {
  return `<div class="cc-kv"><span>${esc(label)}</span><strong>${valueHtml}</strong></div>`
}

function renderAdvisorBody(): string {
  const rec = buildAdvisorRecommendation(
    state.hardware,
    state.values,
    state.config.launch,
    snapshot?.memory.ramTotalBytes ?? null,
  )
  const cpuInfo = snapshot?.cpu
    ? `${snapshot.cpu.logicalCores} logical${snapshot.cpu.hybridDetected ? ` (${snapshot.cpu.pCores ?? 0}P / ${snapshot.cpu.eCores ?? 0}E)` : ''}`
    : null
  const commitPct = snapshot?.memory.commitPressurePct != null
    ? `${snapshot.memory.commitPressurePct.toFixed(1)}%`
    : null

  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Hardware &amp; Topology</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">Refresh</button>
      </div>
      <div class="cc-grid">
        ${metricRow('GPU', na(snapshot?.gpuName ?? state.hardware?.gpu))}
        ${metricRow('Architecture', na(snapshot?.gpuArch ?? state.hardware?.arch))}
        ${metricRow('Dedicated VRAM', bytesOrNa(snapshot?.dedicatedVramBytes ?? state.hardware?.vramBytes ?? null))}
        ${metricRow('Shared GPU Memory', bytesOrNa(snapshot?.sharedGpuMemoryBytes))}
        ${metricRow('Driver GPU Budget', bytesOrNa(snapshot?.driverReportedBudgetBytes))}
        ${metricRow('CPU Topology', na(cpuInfo))}
        ${metricRow('RAM Available / Total', snapshot?.memory.ramTotalBytes != null
          ? `${bytesOrNa(snapshot.memory.ramAvailableBytes)} / ${bytesOrNa(snapshot.memory.ramTotalBytes)}`
          : '<span class="cc-na">Unavailable</span>')}
        ${metricRow('Commit Pressure', na(commitPct))}
        ${metricRow('Cache Drive Free', bytesOrNa(snapshot?.cacheStorage?.freeBytes))}
        ${metricRow('Game Drive Free', bytesOrNa(snapshot?.gameStorage?.freeBytes))}
      </div>
    </div>
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Adaptive Recommendation</h3>
        ${rec ? `<span class="cc-badge ${rec.evidence === 'owner-control-baseline' ? 'ok' : 'warn'}">${esc(rec.tier)} · ${esc(rec.evidence)}</span>` : '<span class="cc-badge">Unavailable</span>'}
      </div>
      ${rec ? `
        <p class="cc-copy">${esc(rec.summary)}</p>
        ${rec.warnings.length ? `<ul class="cc-list warn">${rec.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul>` : ''}
        ${rec.changes.length ? `
          <div class="cc-changes">${rec.changes.map(c => `
            <div class="cc-change-row">
              <code>${esc(c.key)}</code>
              <span>${esc(c.current)} → <strong>${esc(c.proposed)}</strong></span>
            </div>`).join('')}
          </div>
          <div class="cc-actions">
            <button type="button" class="btn sm primary" data-cc-action="apply-advisor" ${isBusyProcess() ? 'disabled' : ''}>Apply recommendation</button>
          </div>` : `<p class="cc-muted">Current settings already match this tier baseline. Frame generation and console profile are never changed silently.</p>`}
      ` : `<p class="cc-muted">GPU VRAM metadata is unavailable. No recommendation can be computed safely.</p>`}
    </div>`
}

function renderTelemetryBody(): string {
  const w = telemetrySnap?.latest
  const rows = w ? [
    metricRow('Native Rendered FPS', esc(w.realFps.toFixed(1))),
    metricRow('Generated / Displayed FPS', w.generatedFps != null ? esc(w.generatedFps.toFixed(1)) : '<span class="cc-na">Unavailable</span>'),
    metricRow('Frame Time (p50 / p95 / p99)', `${w.p50Ms.toFixed(1)} / ${w.p95Ms.toFixed(1)} / ${w.p99Ms.toFixed(1)} ms`),
    metricRow('Max / Jitter', `${w.maxMs.toFixed(1)} ms / ${w.jitterMs.toFixed(1)} ms`),
    metricRow('Hitches (>50 / >100 / >250 ms)', `${w.stalls50} / ${w.stalls100} / ${w.stalls250}`),
    metricRow('Bottleneck Class', esc(w.bottleneck)),
    metricRow('VRAM Peak / Budget Min', w.vramPeakMb != null ? `${w.vramPeakMb} / ${w.vramBudgetMinMb ?? '—'} MiB` : '<span class="cc-na">Unavailable</span>'),
    metricRow('FG Memory Overhead', w.fgMemoryOverheadMb != null ? `${w.fgMemoryOverheadMb} MiB` : '<span class="cc-na">Unavailable</span>'),
    metricRow('Shared GPU Memory', w.sharedGpuMemMb != null ? `${w.sharedGpuMemMb} MiB` : '<span class="cc-na">Unavailable</span>'),
    metricRow('RAM Free Min', w.ramFreeMinMb != null ? `${w.ramFreeMinMb} MiB` : '<span class="cc-na">Unavailable</span>'),
    metricRow('GPU Wait / Present / Residency', `${w.gpuWaitMs.toFixed(2)} / ${w.presentMs.toFixed(2)} / ${w.residencyMs.toFixed(2)} ms`),
    metricRow('Pressure Max / Raises / Recoveries', `${w.pressureMax} / ${w.raises} / ${w.recoveries}`),
  ].join('') : ''

  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>EXJIN Session Telemetry</h3>
        <div class="cc-btn-row">
          <button type="button" class="btn sm ghost" data-cc-action="refresh">Refresh</button>
          <button type="button" class="btn sm" data-cc-action="export-diag">Export diagnostics</button>
        </div>
      </div>
      <p class="cc-muted">${esc(telemetrySnap?.note ?? 'Click Refresh to load EXJIN_TELEMETRY=1 summaries from runtime logs.')}</p>
      ${w ? `<div class="cc-grid">${rows}</div>
        <p class="cc-muted">Source: ${esc(telemetrySnap?.sourceFile ?? 'unknown')} · ${telemetrySnap?.windowCount ?? 0} window(s) · ${w.frames} frames</p>`
        : `<div class="cc-empty">Native FPS, FG overhead, and live hitch counts show as Unavailable until the runtime emits measured <code>EXJIN_TELEMETRY=1</code> logs.</div>`}
    </div>`
}

function renderValidatorBody(): string {
  const report = validateConfiguration({
    values: state.values,
    launch: state.config.launch,
    hardware: state.hardware,
    activeRun: isBusyProcess(),
  })
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Configuration Validator</h3>
        <span class="cc-badge ${report.findings.some(f => f.severity === 'error') ? 'bad' : report.findings.length ? 'warn' : 'ok'}">
          ${report.findings.length} finding(s)
        </span>
      </div>
      ${report.findings.length ? `
        <div class="cc-findings">
          ${report.findings.map(f => `
            <div class="cc-finding ${esc(f.severity)}">
              <div class="cc-finding-head">
                <strong>${esc(f.summary)}</strong>
                <span class="cc-tag">${esc(f.category)}</span>
              </div>
              <p>${esc(f.explanation)}</p>
              ${f.suggestedFix ? `<small>${esc(f.suggestedFix)}</small>` : ''}
            </div>`).join('')}
        </div>` : `<p class="cc-ok">No conflicts or unsupported overrides detected in the active configuration.</p>`}
    </div>
    <div class="cc-card">
      <h3>Config Readback &amp; Timing</h3>
      <div class="cc-readback">
        ${report.readback.slice(0, 12).map(r => `
          <div class="cc-change-row">
            <code>${esc(r.key)}</code>
            <span><strong>${esc(r.saved)}</strong> · <small>${esc(r.timing)}</small></span>
          </div>`).join('')}
      </div>
    </div>`
}

function renderCachesBody(): string {
  const busy = isBusyProcess() || state.updateInstalling
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Shader &amp; Cache Center</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">Scan caches</button>
      </div>
      ${cacheReport ? `
        <div class="cc-grid">
          ${metricRow('Total', esc(formatCacheSize(cacheReport.totalBytes)))}
          ${metricRow('Shader Cache', esc(formatCacheSize(cacheReport.shaderBytes)))}
          ${metricRow('Pipeline Cache', esc(formatCacheSize(cacheReport.pipelineBytes)))}
          ${metricRow('Streaming Cache', esc(formatCacheSize(cacheReport.streamingBytes)))}
          ${metricRow('Temporary', esc(formatCacheSize(cacheReport.temporaryBytes)))}
          ${metricRow('Protected', esc(formatCacheSize(cacheReport.protectedBytes)))}
        </div>
        ${cacheReport.buckets.length ? `
          <div class="cc-buckets">
            ${cacheReport.buckets.map(b => `
              <label class="cc-bucket">
                <input type="checkbox" data-cc-bucket="${esc(b.id)}" ${selectedBuckets.has(b.id) ? 'checked' : ''} ${busy ? 'disabled' : ''}>
                <span class="cc-bucket-main">
                  <strong>${esc(b.label)}</strong>
                  <small>${esc(b.category)} · ${b.fileCount} files · ${esc(b.protection)}</small>
                </span>
                <span class="cc-bucket-size">${esc(formatCacheSize(b.bytes))}</span>
              </label>`).join('')}
          </div>
          <label class="cc-check">
            <input type="checkbox" id="cc-cache-confirm" ${cleanConfirmed ? 'checked' : ''} ${busy ? 'disabled' : ''}>
            <span>I confirm deleting the selected cache entries.</span>
          </label>
          <label class="cc-check">
            <input type="checkbox" id="cc-cache-compat" ${allowCompatibleDelete ? 'checked' : ''} ${busy ? 'disabled' : ''}>
            <span>Allow deleting compatible protected caches (forces rebuild on next launch).</span>
          </label>
          <div class="cc-actions">
            <button type="button" class="btn sm primary" data-cc-action="clean-caches" ${busy || !cleanConfirmed || !selectedBuckets.size ? 'disabled' : ''}>Clean selected</button>
          </div>` : `<p class="cc-muted">No cache files found inside ${esc(cacheReport.root)}.</p>`}
      ` : `<p class="cc-muted">Scan caches to inspect shader, pipeline, streaming, and temporary disk usage.</p>`}
    </div>`
}

function renderModsBody(): string {
  const pw = getPortWatchStatus()
  const busy = isBusyProcess() || state.modsBusy
  return `
    <div class="cc-card">
      <h3>Authorized Local Mod Import</h3>
      <p class="cc-muted">Validates filename safety, symlinks/reparse points, 128 MiB limit, and optional SHA-256. Never executes imported files automatically.</p>
      <div class="cc-field">
        <label>Source file (.dll, .asi, .luau, .zip)</label>
        <div class="cc-btn-row">
          <input class="input" id="cc-mod-path" type="text" value="${esc(modPath)}" placeholder="Choose a local mod file…" readonly>
          <button type="button" class="btn sm" data-cc-action="pick-mod" ${busy ? 'disabled' : ''}>Browse</button>
        </div>
      </div>
      <div class="cc-field">
        <label for="cc-mod-hash">Expected SHA-256 (optional)</label>
        <input class="input" id="cc-mod-hash" type="text" value="${esc(modExpectedHash)}" placeholder="64-character hex digest">
      </div>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-consent" ${modConsent ? 'checked' : ''} ${busy ? 'disabled' : ''}>
        <span>I trust this file and authorize copying it into my mods folder (no automatic execution).</span>
      </label>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-overwrite" ${modOverwrite ? 'checked' : ''} ${busy ? 'disabled' : ''}>
        <span>Allow replacing an existing mod with the same filename.</span>
      </label>
      <div class="cc-actions">
        <button type="button" class="btn sm primary" data-cc-action="import-mod" ${busy || !modPath || !modConsent ? 'disabled' : ''}>Import local mod</button>
      </div>
    </div>
    <div class="cc-card">
      <h3>PortWatch Integration</h3>
      <span class="cc-badge warn">Read-only · Awaiting verified API</span>
      <p class="cc-muted">${esc(pw.reason)}</p>
    </div>`
}

function renderUpdatesBody(): string {
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Native Rust Update Security Policy</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">Refresh</button>
      </div>
      ${policySnap ? `
        <div class="cc-grid">
          ${metricRow('Official Repository', esc(policySnap.officialRepository))}
          ${metricRow('SHA-256 Manifest', policySnap.checksumRequired ? 'Required (strict, unique)' : 'Off')}
          ${metricRow('Max CDN Redirect Hops', esc(String(policySnap.maxRedirectHops)))}
          ${metricRow('Max Package Size', esc(formatCacheSize(policySnap.maxReleaseBytes)))}
          ${metricRow('Beta Channel Policy', policySnap.betaRequiresOptIn ? 'Explicit opt-in required' : 'Open')}
          ${metricRow('Allowed CDNs', esc(policySnap.allowedCdnHosts.join(', ')))}
        </div>
        <p class="cc-muted">Preserved user data: ${esc(policySnap.preservedPaths.join(', '))}</p>
        <p class="cc-muted">Attestation prefix: <code>${esc(policySnap.attestationPrefix)}</code></p>` : `<p class="cc-muted">Loading policy snapshot…</p>`}
      <label class="cc-check">
        <input type="checkbox" id="cc-beta-optin" ${betaOptInNotice ? 'checked' : ''}>
        <span>Beta channel opt-in (informational only; backend updater stays Stable until beta releases are published on Jin990/EXJIN).</span>
      </label>
    </div>`
}

function renderControlCenterBody(): string {
  const tabs: [ControlCenterTab, string][] = [
    ['advisor', 'Advisor'],
    ['telemetry', 'Telemetry'],
    ['validator', 'Validator'],
    ['caches', 'Caches'],
    ['mods', 'Mods'],
    ['updates', 'Updates'],
  ]
  const body = activeTab === 'advisor' ? renderAdvisorBody()
    : activeTab === 'telemetry' ? renderTelemetryBody()
      : activeTab === 'validator' ? renderValidatorBody()
        : activeTab === 'caches' ? renderCachesBody()
          : activeTab === 'mods' ? renderModsBody()
            : renderUpdatesBody()

  return `
    <div class="cc-tabs" role="tablist" aria-label="EXJIN Control Center">
      ${tabs.map(([id, label]) => `
        <button type="button" role="tab" class="cc-tab${activeTab === id ? ' is-active' : ''}"
          aria-selected="${activeTab === id}" data-cc-tab="${id}">${label}</button>`).join('')}
    </div>
    ${lastError ? `<div class="cc-banner error" role="alert">${esc(lastError)}</div>` : ''}
    ${statusLine ? `<div class="cc-banner ok" role="status">${esc(statusLine)}</div>` : ''}
    ${loading ? `<div class="cc-muted">Refreshing native data…</div>` : ''}
    <div class="cc-content">${body}</div>`
}

function paintControlCenter(): void {
  const host = el('control-center-body')
  if (!host) return
  host.innerHTML = renderControlCenterBody()
  wireControls(host)
}

async function refreshActive(): Promise<void> {
  loading = true
  lastError = ''
  paintControlCenter()
  try {
    if (activeTab === 'advisor') {
      snapshot = await invoke<SystemAdvisorSnapshot>('exjin_system_snapshot', { config: state.config })
    } else if (activeTab === 'telemetry') {
      telemetrySnap = await invoke<SessionTelemetrySnapshot>('exjin_read_session_telemetry')
    } else if (activeTab === 'caches') {
      cacheReport = await invoke<CacheScanReport>('exjin_scan_caches', { config: state.config })
    } else if (activeTab === 'updates') {
      policySnap = await invoke<UpdatePolicySnapshot>('exjin_update_policy')
    }
  } catch (err) {
    lastError = String(err)
  } finally {
    loading = false
    paintControlCenter()
  }
}

async function runControlCenterAction(action: string): Promise<void> {
  lastError = ''
  statusLine = ''
  if (action === 'refresh') return refreshActive()
  if (action === 'apply-advisor') {
    const rec = buildAdvisorRecommendation(state.hardware, state.values, state.config.launch, snapshot?.memory.ramTotalBytes ?? null)
    if (!rec) return
    const ok = await applyConfirmedRecommendation(rec, true, async proposed => {
      await invoke('save_settings', { config: state.config, changes: proposed })
      Object.assign(state.values, proposed)
      return true
    }).catch(err => {
      lastError = String(err)
      return false
    })
    if (ok) {
      statusLine = `Applied ${rec.changes.length} verified recommendation(s).`
      setNotice(statusLine)
    }
    paintControlCenter()
    return
  }
  if (action === 'export-diag') {
    const payload = JSON.stringify({
      schema: 'exjin.diagnostics.v1',
      appVersion: state.boot.appVersion,
      consoleProfile: state.config.launch.console,
      resolution: state.config.launch.resolution,
      hardware: snapshot,
      telemetry: telemetrySnap,
      settings: state.values,
    }, null, 2)
    try {
      const saved = await invoke<boolean>('exjin_export_diagnostics_bundle', {
        suggestedName: `exjin-diagnostics-v${state.boot.appVersion}.json`,
        content: sanitizeReportText(payload),
      })
      if (saved) statusLine = 'Privacy-redacted diagnostics exported.'
    } catch (err) {
      lastError = String(err)
    }
    paintControlCenter()
    return
  }
  if (action === 'clean-caches') {
    try {
      const res = await invoke<CacheCleanResult>('exjin_clean_caches', {
        config: state.config,
        bucketIds: [...selectedBuckets],
        confirmed: cleanConfirmed,
        allowCompatible: allowCompatibleDelete,
      })
      statusLine = `Reclaimed ${formatCacheSize(res.reclaimedBytes)} (${res.deletedFiles} files). Skipped protected: ${res.skippedProtected.length}.`
      selectedBuckets.clear()
      cleanConfirmed = false
      await refreshActive()
    } catch (err) {
      lastError = String(err)
      paintControlCenter()
    }
    return
  }
  if (action === 'pick-mod') {
    const picked = await open({
      multiple: false,
      directory: false,
      filters: [{ name: 'EXJIN Mods', extensions: ['dll', 'asi', 'luau', 'zip'] }],
    })
    if (typeof picked === 'string') {
      modPath = picked
      paintControlCenter()
    }
    return
  }
  if (action === 'import-mod') {
    const targetDir = state.mods?.folders.find(f => f.default)?.path ?? state.config.paths.modsDir
    if (!targetDir) {
      lastError = 'No mods folder configured yet. Set your game/runtime path first.'
      paintControlCenter()
      return
    }
    try {
      const res = await invoke<LocalModImportResult>('exjin_import_local_mod', {
        request: {
          sourcePath: modPath,
          targetDir,
          expectedSha256: modExpectedHash.trim() || null,
          userConfirmed: modConsent,
          overwriteConfirmed: modOverwrite,
        },
      })
      statusLine = `Imported ${res.fileName} (${formatCacheSize(res.sizeBytes)}, SHA-256 ${res.sha256.slice(0, 12)}…). Not executed automatically.`
      modPath = ''
      modExpectedHash = ''
      modConsent = false
      modOverwrite = false
    } catch (err) {
      lastError = String(err)
    }
    paintControlCenter()
  }
}

function wireControls(host: HTMLElement): void {
  host.querySelectorAll<HTMLButtonElement>('[data-cc-tab]').forEach(btn => {
    btn.onclick = () => {
      activeTab = btn.dataset.ccTab as ControlCenterTab
      lastError = ''
      statusLine = ''
      void refreshActive()
    }
  })
  host.querySelectorAll<HTMLButtonElement>('[data-cc-action]').forEach(btn => {
    btn.onclick = () => { void runControlCenterAction(btn.dataset.ccAction!) }
  })
  host.querySelectorAll<HTMLInputElement>('[data-cc-bucket]').forEach(box => {
    box.onchange = () => {
      const id = box.dataset.ccBucket!
      if (box.checked) selectedBuckets.add(id)
      else selectedBuckets.delete(id)
      paintControlCenter()
    }
  })
  const ccConfirm = el<HTMLInputElement>('cc-cache-confirm')
  if (ccConfirm) ccConfirm.onchange = () => { cleanConfirmed = ccConfirm.checked; paintControlCenter() }
  const ccCompat = el<HTMLInputElement>('cc-cache-compat')
  if (ccCompat) ccCompat.onchange = () => { allowCompatibleDelete = ccCompat.checked; paintControlCenter() }
  const hashInput = el<HTMLInputElement>('cc-mod-hash')
  if (hashInput) hashInput.oninput = () => { modExpectedHash = hashInput.value }
  const modCons = el<HTMLInputElement>('cc-mod-consent')
  if (modCons) modCons.onchange = () => { modConsent = modCons.checked; paintControlCenter() }
  const modOver = el<HTMLInputElement>('cc-mod-overwrite')
  if (modOver) modOver.onchange = () => { modOverwrite = modOver.checked }
  const betaBox = el<HTMLInputElement>('cc-beta-optin')
  if (betaBox) betaBox.onchange = () => { betaOptInNotice = betaBox.checked }
}

export function openControlCenter(tab?: ControlCenterTab): void {
  if (tab) activeTab = tab
  const drawer = el('control-center-drawer')
  const backdrop = el('cc-backdrop')
  const trigger = el('control-center-trigger')
  if (!drawer) return
  drawer.classList.add('is-open')
  drawer.setAttribute('aria-hidden', 'false')
  backdrop?.classList.add('is-open')
  trigger?.setAttribute('aria-expanded', 'true')
  void refreshActive()
}

export function closeControlCenter(): void {
  const drawer = el('control-center-drawer')
  const backdrop = el('cc-backdrop')
  const trigger = el('control-center-trigger')
  if (!drawer) return
  drawer.classList.remove('is-open')
  drawer.setAttribute('aria-hidden', 'true')
  backdrop?.classList.remove('is-open')
  trigger?.setAttribute('aria-expanded', 'false')
}

export function controlCenterMarkup(closeIcon: string, sparkIcon: string): string {
  return `
    <div class="drawer-backdrop" id="cc-backdrop"></div>
    <aside class="palette-drawer cc-drawer" id="control-center-drawer" role="dialog" aria-modal="true" aria-label="${tx('EXJIN Control Center')}" aria-hidden="true">
      <div class="drawer-head">
        <span class="drawer-head-title">${sparkIcon}<span>${tx('EXJIN Control Center')}</span></span>
        <button type="button" class="btn sm icon-only ghost" id="cc-close-btn" aria-label="${tx('Close')}">${closeIcon}</button>
      </div>
      <div class="drawer-body cc-body" id="control-center-body"></div>
    </aside>`
}

export function wireControlCenterShell(): void {
  const trigger = el('control-center-trigger')
  if (trigger) trigger.onclick = () => openControlCenter()
  const closeBtn = el('cc-close-btn')
  if (closeBtn) closeBtn.onclick = () => closeControlCenter()
  const backdrop = el('cc-backdrop')
  if (backdrop) backdrop.onclick = () => closeControlCenter()
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && el('control-center-drawer')?.classList.contains('is-open')) {
      closeControlCenter()
    }
  })
}
