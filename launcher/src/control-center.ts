// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN Control Center drawer (Antigravity_FK, v0.1.11).
// Connects the 6 original EXJIN TypeScript modules to the 9 native Rust Tauri
// IPC commands. Backend resolves all filesystem roots from validated config —
// this drawer never supplies arbitrary cache or mod destination paths.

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
import { t } from './i18n'
import { saveConfig } from './persistence'
import { el, formatBytes, isBusyProcess, tx } from './render'
import { state } from './state'
import { esc } from './ui'
import { checkForUpdates, showPreviousVersions } from './updates'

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
  formatVersion: string
  frames: number
  nativeFps: number
  generatedFps: number | null
  displayedFps: number | null
  p50Ms: number | null
  p95Ms: number | null
  p99Ms: number | null
  maxMs: number | null
  jitterMs: number | null
  stalls50: number
  stalls100: number
  stalls250: number
  thinInlineMs: number | null
  thinSleepMs: number | null
  thinCloseMs: number | null
  gpuExecMs?: number | null
  computeExecMs?: number | null
  gpuExecMode?: string | null
  gpuExecAlignment?: string | null
  gpuExecIncomplete?: boolean | null
  gpuExecSpanCount?: number | null
  gpuExecContentionDrops?: number | null
  gpuExecDroppedSpans?: number | null
  gpuExecMinFrame?: number | null
  gpuExecMaxFrame?: number | null
  timingIncomplete?: boolean
  gpuWaitMs: number | null
  presentMs: number | null
  residencyMs: number | null
  vramPeakMb: number | null
  vramBudgetMinMb: number | null
  fgMeasuredOverheadMb: number | null
  fgReservedBudgetMb: number | null
  sharedGpuMemMb: number | null
  processWorkingSetMb?: number | null
  processCommitMb?: number | null
  ramFreeMinMb: number | null
  commitFreeMinMb: number | null
  pressureMax: number
  raises: number
  recoveries: number
  schemaVersion: number | null
  droppedSamples: number | null
  pulseOverheadUs: number | null
  fgBackend: string | null
  fgMult: number | null
  appliedActions: string[]
  demandPsoStalls?: number | null
  demandPsoMaxMs?: number | null
  preloadRamSkipped?: number | null
  preloadRamRecoveries?: number | null
  storageReadAvgMs?: number | null
  storageReadMaxMs?: number | null
  residencyCount?: number | null
  residencyAvgMs?: number | null
  residencyMaxMs?: number | null
  lateResources?: number | null
  missingResources?: number | null
  residencyChurn?: number | null
  storageQueueWaiting?: number | null
  storageQueueOldestMs?: number | null
  pendingTextureUpgrades?: number | null
  geometryUploadedMb?: number | null
  windowIndex?: number
  windowId?: string | null
  sampleCount?: number
  startFrame?: number | null
  endFrame?: number | null
  windowKind?: string
  buildFingerprint?: string | null
  sessionId?: string | null
  startupLikely?: boolean
  lowSampleCount?: boolean
  duplicateWindow?: boolean
  overlappingWindow?: boolean
  repeatedMetricsOnly?: boolean
  bottleneck: string
  advisoryMode: string | null
}

interface SessionTelemetrySnapshot {
  schema: string
  available: boolean
  telemetryVersion: string | null
  sourceFile: string | null
  modifiedEpochSecs: number | null
  ageSeconds: number | null
  isStale: boolean
  windowCount: number
  reproducibleWindowCount?: number
  flaggedWindowCount?: number
  latest: TelemetryWindow | null
  recent: TelemetryWindow[]
  note: string
}

interface ExjinRuntimePrefs {
  telemetryEnabled: boolean
  adaptivePolicy: 'off' | 'observe' | 'experimental'
  translationMode?: 'inherit' | 'direct' | 'deferred' | 'auto'
  telemetryWindow: number // Measured in frames (30–3600), NOT seconds.
}

interface CacheBucketInfo {
  id: string
  label: string
  category: string
  path: string
  bytes: number
  fileCount: number
  compatibility: 'compatible' | 'incompatible' | 'unknown'
  compatibilitySource: string
  protection: 'protected' | 'rebuildable' | 'temporary'
}

interface CacheScanReport {
  root: string
  exists: boolean
  totalBytes: number
  shaderBytes: number
  pipelineBytes: number
  directStorageBytes: number
  imageBytes: number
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
  modKind: 'executable' | 'script' | 'archive'
  sizeBytes: number
  sha256: string
  executable: boolean
  scripted: boolean
  autoExecuted: boolean
  activationNote: string
  conflictOverwritten: boolean
}

let activeTab: ControlCenterTab = 'advisor'
let snapshot: SystemAdvisorSnapshot | null = null
let telemetrySnap: SessionTelemetrySnapshot | null = null
let runtimePrefs: ExjinRuntimePrefs = { telemetryEnabled: false, adaptivePolicy: 'off', telemetryWindow: 300, translationMode: 'inherit' }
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
let modUseExtra = false
let modConsent = false
let modOverwrite = false
let betaOptInNotice = false
let onBeforeOpenPaletteClose: (() => void) | null = null

function na(): string {
  return `<span class="cc-na">${esc(t('Unavailable'))}</span>`
}

function textOrNa(value: string | null | undefined): string {
  return value && value.trim() ? esc(value) : na()
}

function bytesOrNa(bytes: number | null | undefined): string {
  return bytes != null && bytes >= 0 ? esc(formatBytes(bytes)) : na()
}

function msOrNa(val: number | null | undefined, digits = 1): string {
  if (val == null || !Number.isFinite(val)) return na()
  return `${val.toFixed(digits)} ms`
}

function lcBadge(kind: 'active' | 'advisory' | 'experimental' | 'restart' | 'unsupported', label: string): string {
  return `<span class="cc-lc ${kind}">${esc(label)}</span>`
}

function taggedMb(val: number | null | undefined, source: 'measured' | 'estimated'): string {
  if (val == null) return na()
  return `${val} MiB <small class="cc-src-tag">${esc(t(source === 'measured' ? 'Measured' : 'Estimated'))}</small>`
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
    {
      driverBudgetBytes: snapshot?.driverReportedBudgetBytes ?? null,
      commitPressurePct: snapshot?.memory.commitPressurePct ?? null,
      hybridCpu: snapshot?.cpu.hybridDetected ?? null,
      pCores: snapshot?.cpu.pCores ?? null,
      eCores: snapshot?.cpu.eCores ?? null,
    },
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
        <h3>${tx('Hardware & Topology')}</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Refresh')}</button>
      </div>
      <div class="cc-grid">
        ${metricRow('GPU', textOrNa(snapshot?.gpuName ?? state.hardware?.gpu))}
        ${metricRow(t('Architecture'), textOrNa(snapshot?.gpuArch ?? state.hardware?.arch))}
        ${metricRow(t('Dedicated VRAM'), bytesOrNa(snapshot?.dedicatedVramBytes ?? state.hardware?.vramBytes ?? null))}
        ${metricRow(t('Shared GPU Memory'), bytesOrNa(snapshot?.sharedGpuMemoryBytes))}
        ${metricRow(t('Driver GPU Budget'), bytesOrNa(snapshot?.driverReportedBudgetBytes))}
        ${metricRow('Budget Source', rec ? esc(rec.budgetSource === 'driver-reported' ? 'Driver-reported' : rec.budgetSource === 'estimated-reserve' ? 'Estimated reserve' : 'Unavailable') : na())}
        ${metricRow(t('CPU Topology'), textOrNa(cpuInfo))}
        ${metricRow(t('RAM Available / Total'), snapshot?.memory.ramTotalBytes != null
          ? `${bytesOrNa(snapshot.memory.ramAvailableBytes)} / ${bytesOrNa(snapshot.memory.ramTotalBytes)}${rec && rec.ramTier !== 'unknown' ? ` · ${esc(rec.ramTier)}` : ''}`
          : na())}
        ${metricRow(t('Commit Pressure'), textOrNa(commitPct))}
        ${metricRow(t('Cache Drive Free'), bytesOrNa(snapshot?.cacheStorage?.freeBytes))}
        ${metricRow(t('Game Drive Free'), bytesOrNa(snapshot?.gameStorage?.freeBytes))}
      </div>
    </div>
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>${tx('Adaptive Recommendation')}</h3>
        ${rec ? `<span class="cc-badge ${rec.evidence === 'owner-control-baseline' ? 'ok' : 'warn'}">${esc(rec.tier)} · ${esc(rec.evidence)}</span>` : `<span class="cc-badge">${tx('Unavailable')}</span>`}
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
            <button type="button" class="btn sm primary" data-cc-action="apply-advisor" ${isBusyProcess() ? 'disabled' : ''}>${tx('Apply recommendation')}</button>
          </div>` : `<p class="cc-muted">Current settings already match this tier baseline. Frame generation and console profile are never changed silently.</p>`}
      ` : `<p class="cc-muted">GPU VRAM metadata is unavailable. No recommendation can be computed safely.</p>`}
    </div>`
}

function renderTelemetryBody(): string {
  const w = telemetrySnap?.latest
  const busy = isBusyProcess()
  const flaggedCount = telemetrySnap?.flaggedWindowCount ?? 0
  const reproCount = telemetrySnap?.reproducibleWindowCount ?? (telemetrySnap ? Math.max(0, telemetrySnap.windowCount - flaggedCount) : 0)
  const framePctText = w && (w.p50Ms != null || w.p95Ms != null || w.p99Ms != null)
    ? `${w.p50Ms != null ? w.p50Ms.toFixed(1) : '—'} / ${w.p95Ms != null ? w.p95Ms.toFixed(1) : '—'} / ${w.p99Ms != null ? w.p99Ms.toFixed(1) : '—'} ms`
    : na()
  const maxJitterText = w && (w.maxMs != null || w.jitterMs != null)
    ? `${w.maxMs != null ? `${w.maxMs.toFixed(1)} ms` : '—'} / ${w.jitterMs != null ? `${w.jitterMs.toFixed(1)} ms` : '—'}`
    : na()
  const residencyText = w && (w.residencyCount != null || w.residencyAvgMs != null || w.residencyMaxMs != null)
    ? `${w.residencyCount ?? '—'} · ${w.residencyAvgMs != null ? w.residencyAvgMs.toFixed(2) : '—'} / ${w.residencyMaxMs != null ? w.residencyMaxMs.toFixed(2) : '—'} ms`
    : na()
  const policyBadge = runtimePrefs.adaptivePolicy === 'experimental'
    ? lcBadge('experimental', 'Experimental')
    : runtimePrefs.adaptivePolicy === 'observe'
      ? lcBadge('advisory', 'Advisory only')
      : lcBadge('active', 'Active')
  const transMode = runtimePrefs.translationMode ?? 'inherit'
  const transBadge = transMode === 'deferred' || transMode === 'auto'
    ? lcBadge('experimental', 'Experimental')
    : lcBadge('active', 'Active')

  const gpuApprox = w?.gpuExecMode === 'list_span_approx' || w?.gpuExecAlignment === 'landed_window'
  const gpuIncomplete = !!w?.gpuExecIncomplete
    || (w?.gpuExecContentionDrops ?? 0) > 0
    || (w?.gpuExecDroppedSpans ?? 0) > 0
    || (w?.droppedSamples ?? 0) > 0
    || !!w?.timingIncomplete
  const execTag = (ms: number | null | undefined) => {
    if (ms == null) return na()
    const badges: string[] = []
    if (gpuApprox) badges.push(`<small class="cc-src-tag warn">${esc('Approx')}</small>`)
    if (gpuIncomplete) badges.push(`<small class="cc-src-tag warn">${esc('Incomplete')}</small>`)
    if (!badges.length) badges.push(`<small class="cc-src-tag">${esc(t('Measured'))}</small>`)
    return `${msOrNa(ms, 2)} ${badges.join(' ')}`
  }
  const gpuSpanDetail = (() => {
    if (w?.gpuExecSpanCount == null && w?.gpuExecDroppedSpans == null && w?.gpuExecContentionDrops == null) return na()
    const parts: string[] = []
    if (w?.gpuExecSpanCount != null) parts.push(`${w.gpuExecSpanCount} spans`)
    if (w?.gpuExecDroppedSpans != null) parts.push(`${w.gpuExecDroppedSpans} dropped`)
    if (w?.gpuExecContentionDrops != null) parts.push(`${w.gpuExecContentionDrops} contention`)
    if (w?.gpuExecMinFrame != null && w?.gpuExecMaxFrame != null) parts.push(`frames ${w.gpuExecMinFrame}–${w.gpuExecMaxFrame}`)
    if (gpuIncomplete) parts.push('<small class="cc-src-tag warn">Incomplete</small>')
    return parts.join(' · ')
  })()

  const rows = w ? [
    metricRow(t('Native FPS'), `${w.nativeFps.toFixed(1)} <small class="cc-src-tag">${esc(t('Measured'))}</small>`),
    metricRow(t('Generated FPS'), w.generatedFps != null ? `${w.generatedFps.toFixed(1)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow(t('Displayed FPS'), w.displayedFps != null ? `${w.displayedFps.toFixed(1)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow(t('Frame Time (p50 / p95 / p99)'), framePctText),
    metricRow(t('Max / Jitter'), maxJitterText),
    metricRow(t('Hitches (>50 / >100 / >250 ms)'), `${w.stalls50} / ${w.stalls100} / ${w.stalls250}`),
    metricRow('Graphics Exec (GPU)', execTag(w.gpuExecMs)),
    metricRow('Compute Exec (GPU)', execTag(w.computeExecMs)),
    metricRow('GPU Timestamp Dropped Spans', w.gpuExecDroppedSpans != null ? `${w.gpuExecDroppedSpans}${w.gpuExecDroppedSpans > 0 ? ' <small class="cc-src-tag warn">Incomplete</small>' : ''}` : na()),
    metricRow('GPU Span Coverage / Mode', `${gpuSpanDetail}${w.gpuExecMode ? ` · <code>${esc(w.gpuExecMode)}</code>` : ''}${w.gpuExecAlignment ? ` (${esc(w.gpuExecAlignment)})` : ''}`),
    metricRow('GPU Fence Wait', w.gpuWaitMs != null ? `${msOrNa(w.gpuWaitMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow('Presentation Wait', w.presentMs != null ? `${msOrNa(w.presentMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow(t('Bottleneck'), w.bottleneck === 'Unavailable' ? na() : esc(w.bottleneck)),
    metricRow(t('VRAM Peak / Budget Min'), w.vramPeakMb != null ? `${w.vramPeakMb} / ${w.vramBudgetMinMb ?? '—'} MiB` : na()),
    metricRow(t('Shared GPU Memory'), taggedMb(w.sharedGpuMemMb, 'measured')),
    metricRow(t('FG Overhead (Actual)'), taggedMb(w.fgMeasuredOverheadMb, 'measured')),
    metricRow(t('FG Reserve (Budget)'), taggedMb(w.fgReservedBudgetMb, 'estimated')),
    metricRow('Process Working Set', taggedMb(w.processWorkingSetMb, 'measured')),
    metricRow('Process Commit', taggedMb(w.processCommitMb, 'measured')),
    metricRow(t('RAM Free Min'), taggedMb(w.ramFreeMinMb, 'measured')),
    metricRow(t('Commit Free Min'), taggedMb(w.commitFreeMinMb, 'measured')),
    metricRow(t('Pressure Max / Raises / Recoveries'), `${w.pressureMax} / ${w.raises} / ${w.recoveries}`),
    metricRow('Dropped / Pulse Overhead', `${w.droppedSamples ?? '—'} / ${w.pulseOverheadUs != null ? `${w.pulseOverheadUs} µs` : '—'}`),
    metricRow('RAM Preload Skips / Recoveries', w.preloadRamSkipped != null || w.preloadRamRecoveries != null ? `${w.preloadRamSkipped ?? '—'} / ${w.preloadRamRecoveries ?? '—'}` : na()),
    metricRow('Demand pipeline stalls / worst (session)', w.demandPsoStalls != null ? `${w.demandPsoStalls} / ${w.demandPsoMaxMs ?? '—'} ms` : na()),
    metricRow('Storage read average / max (session)', w.storageReadAvgMs != null ? `${w.storageReadAvgMs.toFixed(2)} / ${w.storageReadMaxMs?.toFixed(2) ?? '—'} ms` : na()),
    metricRow('GPU residency (n · avg / max)', residencyText),
    metricRow('Late / missing / churn resources', (w.lateResources != null || w.missingResources != null || w.residencyChurn != null) ? `${w.lateResources ?? '—'} / ${w.missingResources ?? '—'} / ${w.residencyChurn ?? '—'}` : na()),
    metricRow('Storage queue / oldest wait', w.storageQueueWaiting != null ? `${w.storageQueueWaiting} / ${w.storageQueueOldestMs ?? '—'} ms` : na()),
    metricRow('Pending texture uploads', w.pendingTextureUpgrades != null ? String(w.pendingTextureUpgrades) : na()),
    metricRow('Geometry uploads (session)', w.geometryUploadedMb != null ? `${w.geometryUploadedMb.toFixed(2)} MiB` : na()),
    metricRow('FG Backend / Mode', `${w.fgBackend == null ? na() : ['off', 'none'].includes(w.fgBackend.toLowerCase()) ? 'Off' : `${esc(w.fgBackend)} ${w.fgMult != null ? `${w.fgMult}×` : na()}`} · ${w.advisoryMode ? esc(w.advisoryMode) : na()}`),
  ].join('') : ''

  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>${tx('Telemetry')}</h3>
        <div class="cc-btn-row">
          <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Refresh')}</button>
          <button type="button" class="btn sm" data-cc-action="export-diag" ${busy ? 'disabled' : ''}>${tx('Export diagnostics')}</button>
        </div>
      </div>
      ${telemetrySnap?.isStale ? `<div class="cc-banner warn" role="status">${tx('Stale session (older than 1 hour)')}</div>` : ''}
      ${flaggedCount > 0 ? `<div class="cc-banner warn" role="status">Window hygiene: ${reproCount} reproducible · ${flaggedCount} flagged (startup / low-sample / duplicate / overlapping / unverified).</div>` : ''}
      ${w && (w.startupLikely || w.lowSampleCount || w.duplicateWindow || w.overlappingWindow || gpuIncomplete) ? `<p class="cc-muted">Latest window flags: ${[w.startupLikely ? 'startup/warmup' : '', w.lowSampleCount ? 'low-sample (<60)' : '', w.duplicateWindow ? 'duplicate (confirmed ID/bounds)' : '', w.overlappingWindow ? 'overlapping frame bounds' : '', gpuIncomplete ? 'incomplete timing/dropped spans' : ''].filter(Boolean).join(', ')}.</p>` : ''}
      ${w?.repeatedMetricsOnly ? `<p class="cc-muted">Note: identical consecutive metrics without explicit window ID/bounds — not proof of a duplicate window.</p>` : ''}
      ${w ? `<p class="cc-muted">Window: <code>${esc(w.windowKind ?? 'unverified-boundaries')}</code>${w.windowId ? ` · ID: <code>${esc(w.windowId)}</code>` : ''} · Samples: ${w.sampleCount ?? w.frames}${w.startFrame != null && w.endFrame != null ? ` · Frames ${w.startFrame}–${w.endFrame}` : ''}${w.buildFingerprint ? ` · Build: <code>${esc(w.buildFingerprint)}</code>` : ''}${w.sessionId ? ` · Session: <code>${esc(w.sessionId)}</code>` : ''}</p>` : ''}
      ${w && (w.nativeFps < 24 || (w.presentMs != null && w.presentMs >= 10) || (w.sharedGpuMemMb != null && w.sharedGpuMemMb >= 512) || (w.ramFreeMinMb != null && w.ramFreeMinMb <= 1024)) ? `
        <div class="cc-banner warn" role="status">
          ${[
            w.nativeFps < 24 ? `Low native FPS (${w.nativeFps.toFixed(1)}): check pacing/pressure before enabling Frame Generation.` : '',
            w.presentMs != null && w.presentMs >= 10 ? `Elevated presentation wait (${w.presentMs.toFixed(2)} ms).` : '',
            w.sharedGpuMemMb != null && w.sharedGpuMemMb >= 512 ? `High shared GPU memory spill (${w.sharedGpuMemMb} MiB).` : '',
            w.ramFreeMinMb != null && w.ramFreeMinMb <= 1024 ? `Critical physical RAM headroom (${w.ramFreeMinMb} MiB free).` : '',
          ].filter(Boolean).join(' ')}
        </div>` : ''}
      ${telemetrySnap?.telemetryVersion ? `<p class="cc-muted">Format: <code>${esc(telemetrySnap.telemetryVersion)}</code>${w?.schemaVersion != null ? ` (schema v${w.schemaVersion})` : ''} · Source: ${esc(telemetrySnap.sourceFile ?? 'unknown')} · ${telemetrySnap.windowCount} window(s)</p>` : ''}
      <p class="cc-muted">${esc(telemetrySnap?.note ?? 'Click Refresh to load EXJIN_TELEMETRY=1 summaries from runtime logs.')}</p>
      ${w ? `<div class="cc-grid">${rows}</div>
        <p class="cc-muted">Adapter VRAM values reflect driver/DXGI measurements, not internal pool estimates. ${gpuApprox ? 'GPU command-list span timings (<code>list_span_approx</code> / <code>landed_window</code>) are approximate and can land 1–2 frames late — not exact per-pass GPU timers. ' : ''}Graphics/compute GPU times are marked Incomplete whenever spans or samples are dropped.</p>
        ${Array.isArray(w.appliedActions) && w.appliedActions.length ? `<p class="cc-muted">Applied actions: <code>${esc(w.appliedActions.join(', '))}</code></p>` : ''}`
        : `<div class="cc-empty">Unmeasured fields remain Unavailable until the runtime emits <code>EXJIN_TELEMETRY=1</code> logs.</div>`}
      ${busy ? `<p class="cc-muted">Diagnostics export becomes available once the game has stopped.</p>` : ''}
    </div>
    <div class="cc-card">
      <h3>${tx('Runtime Telemetry Opt-In')}</h3>
      <p class="cc-muted">Controls map strictly to verified runtime consumers. Adaptive modes default to Safe / Off and apply on the next game launch.</p>
      <label class="cc-check">
        <input type="checkbox" id="cc-pref-telemetry" ${runtimePrefs.telemetryEnabled ? 'checked' : ''}>
        <span>Enable <code>EXJIN_TELEMETRY=1</code> (EXJIN Pulse async telemetry summaries) <span class="cc-lc-row">${lcBadge('active', 'Active')}${lcBadge('restart', 'Restart required')}</span></span>
      </label>
      <div class="cc-field">
        <label for="cc-pref-policy"><code>EXJIN_MODE</code> (Scheduling &amp; memory policy) <span class="cc-lc-row">${policyBadge}${lcBadge('restart', 'Restart required')}</span></label>
        <select class="input" id="cc-pref-policy">
          <option value="off"${runtimePrefs.adaptivePolicy === 'off' ? ' selected' : ''}>Safe / Default (off)</option>
          <option value="observe"${runtimePrefs.adaptivePolicy === 'observe' ? ' selected' : ''}>Diagnostic / Observe (observation-only logging)</option>
          <option value="experimental"${runtimePrefs.adaptivePolicy === 'experimental' ? ' selected' : ''}>Experimental (adaptive reserve + read_pool_trimmed under pressure; streaming caps not yet applied)</option>
        </select>
      </div>
      <div class="cc-field">
        <label for="cc-pref-translation">Command-list translation (A/B testing) <span class="cc-lc-row">${transBadge}${lcBadge('restart', 'Restart required')}</span></label>
        <select class="input" id="cc-pref-translation">
          <option value="inherit"${transMode === 'inherit' ? ' selected' : ''}>Runtime default (direct unless externally overridden)</option>
          <option value="direct"${transMode === 'direct' ? ' selected' : ''}>Direct</option>
          <option value="deferred"${transMode === 'deferred' ? ' selected' : ''}>Deferred (experimental comparison)</option>
          <option value="auto"${transMode === 'auto' ? ' selected' : ''}>Auto (experimental comparison)</option>
        </select>
        <p class="cc-muted">Applies next game launch. Keep graphics settings identical when comparing modes.</p>
      </div>
      <div class="cc-field">
        <label for="cc-pref-window">Report interval (<strong>frames</strong>, 30–3600; default 300 frames — not seconds) <span class="cc-lc-row">${lcBadge('active', 'Active')}${lcBadge('restart', 'Restart required')}</span></label>
        <input class="input" id="cc-pref-window" type="number" min="30" max="3600" step="10" value="${runtimePrefs.telemetryWindow}">
      </div>
      <p class="cc-muted">Not yet emitted / unsupported: ${lcBadge('unsupported', 'Unsupported')} Bloom &amp; Glare Intensity (MK 4fd5737 adds a dynamic floor clamp on <code>lens_flares_screen_res_div_exponent</code> — BrightPass &le;270px flare resolution shift at &gt;1080p/external upscalers, NOT intensity; gamma is not substituted) · Streaming cap enforcement · PortWatch API.</p>
      <div class="cc-actions">
        <button type="button" class="btn sm primary" data-cc-action="save-prefs">${tx('Save')}</button>
      </div>
    </div>`
}

function renderValidatorBody(): string {
  const report = validateConfiguration({
    values: state.values,
    launch: state.config.launch,
    hardware: state.hardware,
    activeRun: isBusyProcess(),
  })
  const hasMipOverride = state.config.launch.mipBias != null && state.config.launch.mipBias !== 0
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>${tx('Validator')}</h3>
        <span class="cc-badge ${report.findings.some(f => f.severity === 'error') ? 'bad' : report.findings.length ? 'warn' : 'ok'}">
          ${report.findings.length} finding(s)
        </span>
      </div>
      ${hasMipOverride ? `
        <div class="cc-banner warn" role="status">
          Numeric Texture LOD bias (<code>${esc(String(state.config.launch.mipBias))}</code>) disables the packaged road correction and can cause flickering/shimmering.
          <div class="cc-actions" style="margin-top:8px">
            <button type="button" class="btn sm primary" id="cc-reset-mipbias" data-cc-action="reset-mipbias" ${isBusyProcess() ? 'disabled' : ''}>Reset Texture LOD bias to Default (auto)</button>
          </div>
        </div>` : ''}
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
      <h3>${tx('Config Readback')}</h3>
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
        <h3>${tx('Shader & Cache Center')}</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Scan caches')}</button>
      </div>
      ${cacheReport ? `
        <div class="cc-grid">
          ${metricRow(t('Total'), esc(formatCacheSize(cacheReport.totalBytes)))}
          ${metricRow(t('Shader Cache'), esc(formatCacheSize(cacheReport.shaderBytes)))}
          ${metricRow(t('Pipeline Cache'), esc(formatCacheSize(cacheReport.pipelineBytes)))}
          ${metricRow('DirectStorage', esc(formatCacheSize(cacheReport.directStorageBytes)))}
          ${metricRow(t('Image Cache'), esc(formatCacheSize(cacheReport.imageBytes)))}
          ${metricRow(t('Streaming Cache'), esc(formatCacheSize(cacheReport.streamingBytes)))}
          ${metricRow(t('Temporary'), esc(formatCacheSize(cacheReport.temporaryBytes)))}
          ${metricRow(t('Protected'), esc(formatCacheSize(cacheReport.protectedBytes)))}
        </div>
        ${cacheReport.buckets.length ? `
          <div class="cc-buckets">
            ${cacheReport.buckets.map(b => `
              <label class="cc-bucket">
                <input type="checkbox" data-cc-bucket="${esc(b.id)}" ${selectedBuckets.has(b.id) ? 'checked' : ''} ${busy ? 'disabled' : ''}>
                <span class="cc-bucket-main">
                  <strong>${esc(b.label)}</strong>
                  <small>${esc(b.category)} · ${b.fileCount} files · ${esc(b.protection)} · ${esc(b.compatibility)} (${esc(b.compatibilitySource)})</small>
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
            <span>Allow deleting protected/unknown caches (may force full shader or DirectStorage rebuild).</span>
          </label>
          <div class="cc-actions">
            <button type="button" class="btn sm primary" data-cc-action="clean-caches" ${busy || !cleanConfirmed || !selectedBuckets.size ? 'disabled' : ''}>${tx('Clean selected')}</button>
          </div>` : `<p class="cc-muted">No cache files found inside ${esc(cacheReport.root)}.</p>`}
      ` : `<p class="cc-muted">Scan caches to inspect shader, pipeline, DirectStorage, image, streaming, and temporary usage.</p>`}
    </div>`
}

function renderModsBody(): string {
  const pw = getPortWatchStatus()
  const busy = isBusyProcess() || state.modsBusy
  return `
    <div class="cc-card">
      <h3>${tx('Authorized Local Mod Import')}</h3>
      <p class="cc-muted">Backend resolves the destination strictly from validated config. Rejects symlinks, junctions, ancestor links, reserved names, and executes nothing automatically.</p>
      <div class="cc-field">
        <label>Source file (.dll, .asi, .luau, .zip)</label>
        <div class="cc-btn-row">
          <input class="input" id="cc-mod-path" type="text" value="${esc(modPath)}" placeholder="Choose a local mod file…" readonly>
          <button type="button" class="btn sm" data-cc-action="pick-mod" ${busy ? 'disabled' : ''}>${tx('Browse')}</button>
        </div>
      </div>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-extra" ${modUseExtra ? 'checked' : ''} ${busy ? 'disabled' : ''}>
        <span>Install into configured extra mods folder instead of default runner <code>mods/</code></span>
      </label>
      <div class="cc-field">
        <label for="cc-mod-hash">Expected SHA-256 (optional)</label>
        <input class="input" id="cc-mod-hash" type="text" value="${esc(modExpectedHash)}" placeholder="64-character hex digest">
      </div>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-consent" ${modConsent ? 'checked' : ''} ${busy ? 'disabled' : ''}>
        <span>I trust this file and authorize importing this executable/scripted mod (never auto-executed).</span>
      </label>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-overwrite" ${modOverwrite ? 'checked' : ''} ${busy ? 'disabled' : ''}>
        <span>Allow replacing an existing regular file with the same filename.</span>
      </label>
      <div class="cc-actions">
        <button type="button" class="btn sm primary" data-cc-action="import-mod" ${busy || !modPath || !modConsent ? 'disabled' : ''}>${tx('Import local mod')}</button>
      </div>
    </div>
    <div class="cc-card">
      <h3>PortWatch</h3>
      <span class="cc-badge warn">Read-only · Awaiting verified API</span>
      <p class="cc-muted">${esc(pw.reason)}</p>
    </div>`
}

function renderUpdatesBody(): string {
  const manual = state.boot?.platform?.updateMode === 'manual'
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>${tx('Update Security Policy')}</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Refresh')}</button>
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
      <div class="cc-actions">
        <button type="button" class="btn sm primary" id="cc-check-updates" data-cc-action="check-updates" ${manual || state.updateChecking || state.updateInstalling ? 'disabled' : ''}>${tx('Check for updates')}</button>
        <button type="button" class="btn sm" id="cc-previous-versions" data-cc-action="previous-versions" ${manual || state.updateInstalling ? 'disabled' : ''}>${tx('Other versions')}</button>
      </div>
      ${manual ? `<p class="cc-muted">Automatic updates are disabled on this platform; download verified releases from Jin990/EXJIN.</p>` : ''}
      <label class="cc-check">
        <input type="checkbox" id="cc-beta-optin" ${betaOptInNotice ? 'checked' : ''}>
        <span>Beta channel opt-in (informational only; backend updater stays Stable until prereleases are published on Jin990/EXJIN).</span>
      </label>
    </div>`
}

function renderControlCenterBody(): string {
  const tabs: [ControlCenterTab, string][] = [
    ['advisor', t('Advisor')],
    ['telemetry', t('Telemetry')],
    ['validator', t('Validator')],
    ['caches', t('Caches')],
    ['mods', t('Mods')],
    ['updates', t('Updates')],
  ]
  const body = activeTab === 'advisor' ? renderAdvisorBody()
    : activeTab === 'telemetry' ? renderTelemetryBody()
      : activeTab === 'validator' ? renderValidatorBody()
        : activeTab === 'caches' ? renderCachesBody()
          : activeTab === 'mods' ? renderModsBody()
            : renderUpdatesBody()

  return `
    <div class="cc-tabs" role="tablist" aria-label="${tx('EXJIN Control Center')}">
      ${tabs.map(([id, label]) => `
        <button type="button" role="tab" class="cc-tab${activeTab === id ? ' is-active' : ''}"
          aria-selected="${activeTab === id}" data-cc-tab="${id}">${esc(label)}</button>`).join('')}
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
      snapshot = await invoke<SystemAdvisorSnapshot>('exjin_system_snapshot')
    } else if (activeTab === 'telemetry') {
      const [tel, prefs] = await Promise.all([
        invoke<SessionTelemetrySnapshot>('exjin_read_session_telemetry'),
        invoke<ExjinRuntimePrefs>('exjin_get_runtime_prefs'),
      ])
      telemetrySnap = tel
      runtimePrefs = prefs
    } else if (activeTab === 'caches') {
      cacheReport = await invoke<CacheScanReport>('exjin_scan_caches')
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
  if (action === 'check-updates') {
    await checkForUpdates(true)
    statusLine = state.updateCheckError
      ? ''
      : state.updateInfo?.updateAvailable
        ? `Update available: v${state.updateInfo.latestVersion}`
        : "You're up to date."
    if (state.updateCheckError) lastError = state.updateCheckError
    paintControlCenter()
    return
  }
  if (action === 'previous-versions') {
    closeControlCenter(false)
    void showPreviousVersions()
    return
  }
  if (action === 'reset-mipbias') {
    const previous = state.config.launch.mipBias
    state.config.launch.mipBias = null
    try {
      await saveConfig('Texture LOD bias')
      statusLine = 'Cleared numeric Texture LOD bias override (now Default / auto).'
    } catch (err) {
      state.config.launch.mipBias = previous
      lastError = String(err)
    }
    paintControlCenter()
    return
  }
  if (action === 'apply-advisor') {
    const rec = buildAdvisorRecommendation(state.hardware, state.values, state.config.launch, snapshot?.memory.ramTotalBytes ?? null, {
      driverBudgetBytes: snapshot?.driverReportedBudgetBytes ?? null,
      commitPressurePct: snapshot?.memory.commitPressurePct ?? null,
      hybridCpu: snapshot?.cpu.hybridDetected ?? null,
      pCores: snapshot?.cpu.pCores ?? null,
      eCores: snapshot?.cpu.eCores ?? null,
    })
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
  if (action === 'save-prefs') {
    try {
      const clampedWindow = Math.max(30, Math.min(3600, Math.round(Number(runtimePrefs.telemetryWindow) || 300)))
      runtimePrefs = await invoke<ExjinRuntimePrefs>('exjin_set_runtime_prefs', {
        prefs: { ...runtimePrefs, telemetryWindow: clampedWindow },
      })
      statusLine = `Saved runtime prefs (telemetry=${runtimePrefs.telemetryEnabled ? 'on' : 'off'}, mode=${runtimePrefs.adaptivePolicy}, translation=${runtimePrefs.translationMode ?? 'inherit'}, window=${runtimePrefs.telemetryWindow} frames). Applies next launch.`
    } catch (err) {
      lastError = String(err)
    }
    paintControlCenter()
    return
  }
  if (action === 'export-diag') {
    const payload = JSON.stringify({
      schema: 'exjin.diagnostics.v2',
      appVersion: state.boot.appVersion,
      consoleProfile: state.config.launch.console,
      resolution: state.config.launch.resolution,
      hardware: snapshot,
      runtimePrefs,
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
    try {
      const res = await invoke<LocalModImportResult>('exjin_import_local_mod', {
        request: {
          sourcePath: modPath,
          useExtraModsDir: modUseExtra,
          expectedSha256: modExpectedHash.trim() || null,
          userConfirmed: modConsent,
          overwriteConfirmed: modOverwrite,
        },
      })
      statusLine = `Imported ${res.fileName} (${res.modKind}, ${formatCacheSize(res.sizeBytes)}, SHA-256 ${res.sha256.slice(0, 12)}…). ${res.activationNote}`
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
  const prefTel = el<HTMLInputElement>('cc-pref-telemetry')
  if (prefTel) prefTel.onchange = () => { runtimePrefs = { ...runtimePrefs, telemetryEnabled: prefTel.checked } }
  const prefPol = el<HTMLSelectElement>('cc-pref-policy')
  if (prefPol) prefPol.onchange = () => { runtimePrefs = { ...runtimePrefs, adaptivePolicy: prefPol.value as ExjinRuntimePrefs['adaptivePolicy'] } }
  const prefTranslation = el<HTMLSelectElement>('cc-pref-translation')
  if (prefTranslation) prefTranslation.onchange = () => {
    runtimePrefs = { ...runtimePrefs, translationMode: prefTranslation.value as ExjinRuntimePrefs['translationMode'] }
  }
  const prefWin = el<HTMLInputElement>('cc-pref-window')
  if (prefWin) prefWin.oninput = () => { runtimePrefs = { ...runtimePrefs, telemetryWindow: Number(prefWin.value) } }
  const modExtra = el<HTMLInputElement>('cc-mod-extra')
  if (modExtra) modExtra.onchange = () => { modUseExtra = modExtra.checked }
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
  onBeforeOpenPaletteClose?.()
  if (tab) activeTab = tab
  const drawer = el('control-center-drawer')
  const backdrop = el('cc-backdrop')
  const trigger = el('control-center-trigger')
  const frame = el('app-frame')
  if (!drawer) return
  if (frame) frame.inert = true
  drawer.classList.add('open')
  drawer.setAttribute('aria-hidden', 'false')
  backdrop?.classList.add('open')
  trigger?.setAttribute('aria-expanded', 'true')
  drawer.querySelector<HTMLElement>('button')?.focus()
  void refreshActive()
}

export function closeControlCenter(restoreFocus = true): void {
  const drawer = el('control-center-drawer')
  const backdrop = el('cc-backdrop')
  const trigger = el('control-center-trigger')
  const frame = el('app-frame')
  if (!drawer || !drawer.classList.contains('open')) return
  drawer.classList.remove('open')
  drawer.setAttribute('aria-hidden', 'true')
  backdrop?.classList.remove('open')
  trigger?.setAttribute('aria-expanded', 'false')
  if (frame && !state.paletteOpen) frame.inert = false
  if (restoreFocus) trigger?.focus()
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

export function wireControlCenterShell(closePalette?: () => void): void {
  onBeforeOpenPaletteClose = closePalette ?? null
  const trigger = el('control-center-trigger')
  if (trigger) trigger.onclick = () => openControlCenter()
  const closeBtn = el('cc-close-btn')
  if (closeBtn) closeBtn.onclick = () => closeControlCenter()
  const backdrop = el('cc-backdrop')
  if (backdrop) backdrop.onclick = () => closeControlCenter()
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && el('control-center-drawer')?.classList.contains('open')) {
      event.preventDefault()
      closeControlCenter()
    }
  })
}
