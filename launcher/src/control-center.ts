// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN Control Center drawer (Antigravity_FK, v0.1.11).
// Connects the 6 original EXJIN TypeScript modules to the 9 native Rust Tauri
// IPC commands. Backend resolves all filesystem roots from validated config —
// this drawer never supplies arbitrary cache or mod destination paths.

import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import {
  analyzeModHealth,
  applyConfirmedRecommendation,
  assessCacheHealth,
  buildAdvisorRecommendation,
  describeEffectivePacingState,
  formatCacheSize,
  formatCoveragePct,
  FRAME_PACING_CONTRACT,
  isUnobservedPacingState,
  LIGHTING_CONTRACT,
  parseModManifest,
  renderFrameTimeHistoryChart,
  resolveEffectiveControllerAuthority,
  validateConfiguration,
  VRAM_TIER_GUIDANCE,
  type FramePacingModeId,
  type LocalModManifest,
} from './exjin'
import { frameGenerationStatus, streamingStatus } from './exjin/telemetry-evidence'
import { buildRealFpsProfile, type RealFpsTier } from './exjin/real-fps-profile'
import { analyzeHardwareCapabilities } from './exjin/hardware-advisor'
import { outputSize, resolutionChoices } from './controls'
import { applyPreset } from './graphics-presets'
import { setNotice } from './feedback'
import { t } from './i18n'
import type { ModList } from './mods'
import { saveConfig, saveTitleSettingsBatch } from './persistence'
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
  low1Fps?: number | null
  low01Fps?: number | null
  avgMs?: number | null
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
  prepMs?: number | null
  psoWaitMs?: number | null
  dominantSpikeCause?: string | null
  gpuExecCoveragePct?: number | null
  framePacingMode?: string | null
  framePacingEffective?: string | null
  internalVramMb?: number | null
  windowPhase?: string | null
  // MK 8164eb6 true DXGI adapter-wide LOCAL VRAM usage, budget, and physical dedicated capacity
  adapterVramUsedMb?: number | null
  adapterVramBudgetMb?: number | null
  adapterVramDedicatedMb?: number | null
  // MK 8164eb6 GPU span overflow / skipped-list split (distinct from contention drops)
  gpuExecOverflowDrops?: number | null
  gpuExecSkippedLists?: number | null
  // MK 8164eb6 XeSS FG PresentStatus raw measured counters (separate from derived FPS)
  xefgPresents?: number | null
  xefgUntagged?: number | null
  xefgPauses?: number | null
  xefgFailed?: number | null
  xefgSleepMs?: number | null
  xefgSleepMaxMs?: number | null
  xefgLastResult?: number | null
  xefgLastEnabled?: boolean | null
  // MK 890ba02 final additive v0.1.14 contract fields
  phase?: string | null
  titlePoolUsedMb?: number | null
  titlePoolBudgetMb?: number | null
  gpuExecOutOfWindowSpans?: number | null
  presentedFps?: number | null
  xefgInvalidStatus?: number | null
  xefgShownValidPresents?: number | null
  xefgTelemetryDrops?: number | null
  streamReadAvgMs?: number | null
  streamQOldestMs?: number | null
  streamLateResources?: number | null
  streamMissingResources?: number | null
  flowDeadlineMs?: number | null
  flowSpikeActive?: boolean | null
  flowOwner?: string | null
  // MK v0.1.15 (471c582..bb90bb6) independent authority, acks, and sequence ordering
  telemetryActive?: boolean | null
  policyMode?: string | null
  settingsAck?: Record<string, { value: string; state: string; raw?: string }> | null
  settingsAckSeq?: number | null
  ackOutOfOrder?: boolean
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
  translationProfileDistrusted?: boolean
  translationDistrustSignature?: string | null
  telemetryActive?: boolean | null
  policyMode?: string | null
  activeBuildFingerprint?: string | null
  activeSessionId?: string | null
  latestSettingsAck?: Record<string, { value: string; state: string; raw?: string }> | null
  latestSettingsAckSeq?: number | null
  staleSessionWindowsDropped?: number
  outOfOrderAckWindows?: number
  latest: TelemetryWindow | null
  recent: TelemetryWindow[]
  note: string
}

interface ExjinRuntimePrefs {
  telemetryEnabled: boolean
  adaptivePolicy: 'off' | 'observe' | 'experimental'
  translationMode?: 'inherit' | 'direct' | 'deferred' | 'auto'
  pcHeapMb?: 'auto' | '32' | '64' | '128'
  framePacingMode?: FramePacingModeId
  streamPolicy?: 'baseline' | 'deadline'
  gpuTimestamps?: boolean
  weatherMode?: 'dynamic' | 'clear' | 'cloudy' | 'overcast' | 'rain' | 'storm' | 'fog'
  timeMode?: 'auto' | 'morning' | 'afternoon' | 'sunset' | 'night' | 'custom'
  timeHour?: number
  timeFreeze?: boolean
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

type ModDestinationKind = 'default' | 'extra' | 'vise-plugin' | 'vise-script'

interface LocalModPreview {
  fileName: string
  modKind: string
  destinationKind: ModDestinationKind
  installMode: 'installed' | 'vise-scripts' | 'stored-only'
  sizeBytes: number
  sha256: string
  executable: boolean
  scripted: boolean
  conflictExists: boolean
  archiveSafe: boolean
  archiveLayout: 'single-file' | 'vise-scripts' | 'stored-only'
  archiveEntryCount: number
  archiveUncompressedBytes: number
  archiveExecutables: string[]
  archiveScripts: string[]
  manifestJson: string | null
  warnings: string[]
  errors: string[]
}

let activeTab: ControlCenterTab = 'advisor'
let snapshot: SystemAdvisorSnapshot | null = null
let telemetrySnap: SessionTelemetrySnapshot | null = null
let runtimePrefs: ExjinRuntimePrefs = { telemetryEnabled: false, adaptivePolicy: 'off', telemetryWindow: 300, translationMode: 'inherit', pcHeapMb: 'auto', framePacingMode: 'default', streamPolicy: 'baseline' }
let cacheReport: CacheScanReport | null = null
let policySnap: UpdatePolicySnapshot | null = null
let modList: ModList | null = null
let modPreview: LocalModPreview | null = null
let modManifest: LocalModManifest | null = null
let modPreviewSeq = 0
let modUninstallTarget: { path: string; folderKind: ModDestinationKind; label: string } | null = null
let loading = false
let lastError = ''
let statusLine = ''
let selectedBuckets = new Set<string>()
let cleanConfirmed = false
let allowCompatibleDelete = false
let modPath = ''
let modExpectedHash = ''
let modDestKind: ModDestinationKind = 'default'
let modConsent = false
let modOverwrite = false
let onBeforeOpenPaletteClose: (() => void) | null = null

function resetModPreviewState(): void {
  modPreviewSeq++
  modPreview = null
  modManifest = null
  modConsent = false
  modOverwrite = false
  modExpectedHash = ''
}

function buildAdvisorContext() {
  const w = telemetrySnap?.latest
  return {
    driverBudgetBytes: snapshot?.driverReportedBudgetBytes ?? null,
    commitPressurePct: snapshot?.memory.commitPressurePct ?? null,
    hybridCpu: snapshot?.cpu.hybridDetected ?? null,
    pCores: snapshot?.cpu.pCores ?? null,
    eCores: snapshot?.cpu.eCores ?? null,
    telemetry: w ? {
      isStale: !!telemetrySnap?.isStale,
      windowKind: w.windowKind,
      timingIncomplete: !!w.timingIncomplete || !!w.gpuExecIncomplete || (w.gpuExecDroppedSpans ?? 0) > 0,
      gpuExecOverflowDrops: w.gpuExecOverflowDrops ?? null,
      gpuExecOutOfWindowSpans: w.gpuExecOutOfWindowSpans ?? null,
      gpuExecMode: w.gpuExecMode ?? null,
      startupLikely: !!w.startupLikely,
      lowSampleCount: !!w.lowSampleCount,
      duplicateWindow: !!w.duplicateWindow,
      overlappingWindow: !!w.overlappingWindow,
      buildFingerprint: w.buildFingerprint ?? null,
      sessionId: w.sessionId ?? null,
      activeProfile: null,
      configuredProfile: state.config.activeProfile ?? null,
      nativeFps: w.nativeFps,
      avgMs: w.avgMs ?? null,
      p50Ms: w.p50Ms,
      p95Ms: w.p95Ms,
      p99Ms: w.p99Ms,
      maxMs: w.maxMs ?? null,
      jitterMs: w.jitterMs ?? null,
      stalls50: w.stalls50 ?? null,
      stalls100: w.stalls100 ?? null,
      stalls250: w.stalls250 ?? null,
      low1Fps: w.low1Fps ?? null,
      low01Fps: w.low01Fps ?? null,
      gpuWaitMs: w.gpuWaitMs ?? null,
      presentMs: w.presentMs ?? null,
      thinInlineMs: w.thinInlineMs ?? null,
      thinSleepMs: w.thinSleepMs ?? null,
      fgMult: w.fgMult ?? null,
      bottleneck: w.bottleneck,
      vramPeakMb: w.vramPeakMb,
      vramBudgetMinMb: w.vramBudgetMinMb,
      sharedGpuMemMb: w.sharedGpuMemMb,
      ramFreeMinMb: w.ramFreeMinMb,
      commitFreeMinMb: w.commitFreeMinMb,
      processCommitMb: w.processCommitMb ?? null,
      fgMeasuredOverheadMb: w.fgMeasuredOverheadMb,
      fgReservedBudgetMb: w.fgReservedBudgetMb,
      demandPsoStalls: w.demandPsoStalls ?? null,
      lateResources: w.streamLateResources ?? w.lateResources ?? null,
      missingResources: w.streamMissingResources ?? w.missingResources ?? null,
      residencyChurn: w.residencyChurn ?? null,
      storageQueueWaiting: w.storageQueueWaiting ?? null,
      dominantSpikeCause: w.dominantSpikeCause ?? null,
      windowPhase: w.phase ?? w.windowPhase ?? null,
      framePacingEffective: w.framePacingEffective ?? null,
      internalVramMb: w.internalVramMb ?? null,
      adapterVramUsedMb: w.adapterVramUsedMb ?? null,
      adapterVramBudgetMb: w.adapterVramBudgetMb ?? null,
      adapterVramDedicatedMb: w.adapterVramDedicatedMb ?? null,
      appliedActions: w.appliedActions ?? null,
    } : null,
  }
}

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

function taggedMb(val: number | null | undefined, source: 'measured' | 'estimated'): string {
  if (val == null) return na()
  return `${val} MiB <small class="cc-src-tag">${esc(t(source === 'measured' ? 'Measured' : 'Estimated'))}</small>`
}

function metricRow(label: string, valueHtml: string): string {
  return `<div class="cc-kv"><span>${esc(label)}</span><strong>${valueHtml}</strong></div>`
}

function realFpsProfile(tier: RealFpsTier) {
  const caps = analyzeHardwareCapabilities(state.hardware)
  const launch = state.config.launch
  return buildRealFpsProfile({
    output: outputSize(launch.console, launch.resolution, state.hardware, launch.ultrawide),
    tier,
    values: state.values,
    definitions: state.definitions,
    resolutions: resolutionChoices(state.definitions),
    supportsDlss: caps.supportsDlss,
    supportsFsr: caps.supportsFsr,
    supportsXess: caps.supportsXess,
    pins: state.config.linux?.pins,
  })
}

function renderRealFpsProfiles(): string {
  return `
    <div class="cc-card">
      <h3>Real FPS profiles (frame generation off)</h3>
      <p class="cc-muted">Optional lower rendering workload. Lower output resolution trades image detail for performance; no FPS guarantee and no change to engine backend or shader cache.</p>
      ${(['936p', '720p'] as const).map(tier => {
        const plan = realFpsProfile(tier)
        const changes = Object.entries(plan.settings).map(([key, value]) =>
          `<div class="cc-change-row"><code>${esc(key)}</code><span>${esc(state.values[key] ?? 'default')} → <strong>${esc(value)}</strong></span></div>`).join('')
        return `<div class="cc-changes">
          <strong>${tier === '936p' ? 'FPS boost · up to 936p' : 'Maximum FPS · up to 720p'}</strong>
          ${plan.launch.resolution ? `<div class="cc-change-row"><code>Output resolution</code><span>${esc(plan.currentOutput)} → <strong>${esc(plan.proposedOutput)}</strong> (${plan.outputPixelReductionPct.toFixed(0)}% fewer output pixels)</span></div>` : ''}
          ${changes}
          ${plan.pinned.length ? `<p class="cc-muted">Pinned settings left unchanged: ${esc(plan.pinned.join(', '))}</p>` : ''}
          ${plan.blockedReason ? `<p class="cc-muted">${esc(plan.blockedReason)}</p>` : ''}
          <button type="button" class="btn sm" data-cc-action="real-fps-${tier}" ${!plan.available || isBusyProcess() || state.editingProfile || state.hardwarePending || !state.settingsLoaded || state.savingCount > 0 ? 'disabled' : ''}>Apply ${tier} FPS profile</button>
        </div>`
      }).join('')}
    </div>`
}

function renderAdvisorBody(): string {
  const rec = buildAdvisorRecommendation(
    state.hardware,
    state.values,
    state.config.launch,
    snapshot?.memory.ramTotalBytes ?? null,
    buildAdvisorContext(),
  )
  const cpuInfo = snapshot?.cpu
    ? `${snapshot.cpu.logicalCores} logical${snapshot.cpu.hybridDetected ? ` (${snapshot.cpu.pCores ?? 0}P / ${snapshot.cpu.eCores ?? 0}E)` : ''}`
    : null
  const commitPct = snapshot?.memory.commitPressurePct != null
    ? `${snapshot.memory.commitPressurePct.toFixed(1)}%`
    : null
  const srcTag = (s: string) =>
    `<small class="cc-src-tag${s === 'stale' || s === 'incomplete' ? ' warn' : ''}">${esc(s)}</small>`

  return `
    ${renderRealFpsProfiles()}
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
        ${metricRow(t('Driver GPU Budget'), snapshot?.driverReportedBudgetBytes != null
          ? `${bytesOrNa(snapshot.driverReportedBudgetBytes)} ${srcTag('measured')}`
          : rec?.evidenceSources.vramBudget === 'measured'
            ? `${rec.estimatedBudgetGiB.toFixed(2)} GiB ${srcTag('measured')}`
            : na())}
        ${metricRow('Budget Source', rec ? `${esc(rec.budgetSource === 'driver-reported' ? 'Driver-reported' : rec.budgetSource === 'estimated-reserve' ? 'Estimated reserve' : 'Unavailable')} ${srcTag(rec.evidenceSources.vramBudget)}` : na())}
        ${metricRow('Telemetry Evidence', rec ? srcTag(rec.evidenceSources.telemetry) : na())}
        ${metricRow('FG Memory Source', rec ? srcTag(rec.evidenceSources.fgOverhead) : na())}
        ${metricRow(t('CPU Topology'), textOrNa(cpuInfo))}
        ${metricRow('Worker Advice (Advisory)', rec?.cpuWorkerAdvice.recommendedSubrenderWorkers != null
          ? `${rec.cpuWorkerAdvice.recommendedSubrenderWorkers} worker(s) ${srcTag('advisory')}`
          : na())}
        ${metricRow(t('RAM Available / Total'), snapshot?.memory.ramTotalBytes != null
          ? `${bytesOrNa(snapshot.memory.ramAvailableBytes)} / ${bytesOrNa(snapshot.memory.ramTotalBytes)}${rec && rec.ramTier !== 'unknown' ? ` · ${esc(rec.ramTier)}` : ''}`
          : na())}
        ${metricRow(t('Commit Pressure'), textOrNa(commitPct))}
        ${metricRow(t('Cache Drive Free'), bytesOrNa(snapshot?.cacheStorage?.freeBytes))}
        ${metricRow(t('Game Drive Free'), bytesOrNa(snapshot?.gameStorage?.freeBytes))}
      </div>
      ${rec ? `<p class="cc-muted">CPU/shader prep hint: ${esc(rec.cpuWorkerAdvice.shaderPrepHint)} (${esc(rec.cpuWorkerAdvice.basis)}; never applied automatically).</p>` : ''}
    </div>
    ${rec?.pacingRecommendations.length ? `
      <div class="cc-card">
        <div class="cc-card-head">
          <h3>Frame Pacing &amp; Memory Advice</h3>
          <span class="cc-badge warn">Advisory only</span>
        </div>
        <ul class="cc-list warn">${rec.pacingRecommendations.map(item => `<li>${esc(item)}</li>`).join('')}</ul>
        <p class="cc-muted">Evidence-based guidance only — EXJIN never lowers graphics quality or enables experimental flags automatically.</p>
      </div>` : ''}
    ${rec?.measuredFindings.length ? `
      <div class="cc-card">
        <div class="cc-card-head">
          <h3>Measured Runtime Evidence</h3>
          <span class="cc-badge ${rec.evidenceSources.telemetry === 'measured' ? 'ok' : 'warn'}">${esc(rec.evidenceSources.telemetry)}</span>
        </div>
        <ul class="cc-list">${rec.measuredFindings.map(m => `<li>${esc(m)}</li>`).join('')}</ul>
      </div>` : ''}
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
    </div>
    <div class="cc-card">
      <h3>VRAM Tier Guidance (Reference)</h3>
      <div class="cc-readback">
        ${VRAM_TIER_GUIDANCE.map(g => `
          <div class="cc-change-row">
            <strong>${esc(g.tier)}</strong>
            <span><code>${esc(g.presetId)}</code> · ${esc(g.evidence === 'owner-control-baseline' ? 'RTX 3050 baseline' : 'Untested')} — ${esc(g.summary)}</span>
          </div>`).join('')}
      </div>
    </div>`
}

function renderTelemetryBody(): string {
  const w = telemetrySnap?.latest
  const busy = isBusyProcess()
  const flaggedCount = telemetrySnap?.flaggedWindowCount ?? 0
  const reproCount = telemetrySnap?.reproducibleWindowCount ?? (telemetrySnap ? Math.max(0, telemetrySnap.windowCount - flaggedCount) : 0)
  const historyChart = renderFrameTimeHistoryChart(telemetrySnap?.recent ?? (w ? [w] : []), !!telemetrySnap?.isStale)
  const framePctText = w && (w.p50Ms != null || w.p95Ms != null || w.p99Ms != null)
    ? `${w.p50Ms != null ? w.p50Ms.toFixed(1) : '—'} / ${w.p95Ms != null ? w.p95Ms.toFixed(1) : '—'} / ${w.p99Ms != null ? w.p99Ms.toFixed(1) : '—'} ms`
    : na()
  const maxJitterText = w && (w.maxMs != null || w.jitterMs != null)
    ? `${w.maxMs != null ? `${w.maxMs.toFixed(1)} ms` : '—'} / ${w.jitterMs != null ? `${w.jitterMs.toFixed(1)} ms` : '—'}`
    : na()
  const residencyText = w && (w.residencyCount != null || w.residencyAvgMs != null || w.residencyMaxMs != null)
    ? `${w.residencyCount ?? '—'} · ${w.residencyAvgMs != null ? w.residencyAvgMs.toFixed(2) : '—'} / ${w.residencyMaxMs != null ? w.residencyMaxMs.toFixed(2) : '—'} ms`
    : na()
  const reqPacingMode: FramePacingModeId = runtimePrefs.framePacingMode ?? 'default'
  const effectivePolicyTag = w?.advisoryMode
    ? `${esc(w.advisoryMode)} <small class="cc-src-tag${telemetrySnap?.isStale ? ' hist' : ''}">${esc(telemetrySnap?.isStale ? 'Historical' : t('Measured'))}</small>`
    : na()
  const effectivePacingDecoded = describeEffectivePacingState(w?.framePacingEffective)
  const effectivePacingTag = isUnobservedPacingState(w?.framePacingEffective)
    ? `<span class="cc-na">Unobserved</span> <small class="cc-src-tag hist">Awaiting FLIP</small>`
    : effectivePacingDecoded
      ? `${esc(effectivePacingDecoded)} <small class="cc-src-tag${telemetrySnap?.isStale ? ' hist' : ''}">${esc(telemetrySnap?.isStale ? 'Historical' : t('Measured'))}</small>`
      : na()

  const gpuApprox = w?.gpuExecMode === 'list_span_approx'
    || w?.gpuExecAlignment === 'landed_window'
    || w?.gpuExecAlignment === 'recorded_frame_landed_window'
  const gpuIncomplete = !!w?.gpuExecIncomplete
    || (w?.gpuExecContentionDrops ?? 0) > 0
    || (w?.gpuExecOverflowDrops ?? 0) > 0
    || (w?.gpuExecSkippedLists ?? 0) > 0
    || (w?.gpuExecOutOfWindowSpans ?? 0) > 0
    || (w?.gpuExecDroppedSpans ?? 0) > 0
    || (w?.droppedSamples ?? 0) > 0
    || !!w?.timingIncomplete
  const execTag = (ms: number | null | undefined) => {
    if (ms == null || gpuIncomplete) return na()
    const badges: string[] = []
    if (gpuApprox) badges.push(`<small class="cc-src-tag warn">${esc('Approx')}</small>`)
    if (!badges.length) badges.push(`<small class="cc-src-tag">${esc(t('Measured'))}</small>`)
    return `${msOrNa(ms, 2)} ${badges.join(' ')}`
  }
  const coverageInfo = formatCoveragePct(w?.gpuExecCoveragePct)
  const gpuSpanDetail = (() => {
    if (w?.gpuExecSpanCount == null && w?.gpuExecDroppedSpans == null && w?.gpuExecContentionDrops == null && w?.gpuExecOverflowDrops == null && w?.gpuExecSkippedLists == null && w?.gpuExecCoveragePct == null) return na()
    const parts: string[] = []
    if (w?.gpuExecSpanCount != null) parts.push(`${w.gpuExecSpanCount} spans`)
    if (w?.gpuExecCoveragePct != null) {
      parts.push(coverageInfo.invalidOutOfRange
        ? `<small class="cc-src-tag warn">${esc(coverageInfo.text)}</small>`
        : `${esc(coverageInfo.text)} frame coverage`)
    }
    if (w?.gpuExecOverflowDrops != null) parts.push(`${w.gpuExecOverflowDrops} overflow`)
    if (w?.gpuExecContentionDrops != null) parts.push(`${w.gpuExecContentionDrops} contention`)
    if (w?.gpuExecSkippedLists != null) parts.push(`${w.gpuExecSkippedLists} skipped lists`)
    if (w?.gpuExecDroppedSpans != null) parts.push(`${w.gpuExecDroppedSpans} dropped`)
    if (w?.gpuExecMinFrame != null && w?.gpuExecMaxFrame != null) parts.push(`frames ${w.gpuExecMinFrame}–${w.gpuExecMaxFrame}`)
    if (gpuIncomplete) parts.push('<small class="cc-src-tag warn">Incomplete</small>')
    return parts.join(' · ')
  })()

  const measuredOrHist = (valHtml: string) =>
    telemetrySnap?.isStale ? `${valHtml} <small class="cc-src-tag hist">Historical</small>` : valHtml
  const lowFpsText = w && (w.low1Fps != null || w.low01Fps != null)
    ? `${w.low1Fps != null ? w.low1Fps.toFixed(1) : '—'} / ${w.low01Fps != null ? w.low01Fps.toFixed(1) : '—'} <small class="cc-src-tag">${esc(t('Measured'))}</small>`
    : na()
  const avgFrameText = w?.avgMs != null
    ? `${msOrNa(w.avgMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>`
    : w && Number.isFinite(w.nativeFps) && w.nativeFps > 0
      ? `${(1000 / w.nativeFps).toFixed(2)} ms <small class="cc-src-tag est">Estimated</small>`
      : na()

  // Strictly separate physical capacity, DXGI adapter LOCAL memory, legacy title pool, tracked pool, and shared NON_LOCAL memory.
  const dxgiAdapterText = w?.adapterVramUsedMb != null
    ? measuredOrHist(`${w.adapterVramUsedMb} / ${w.adapterVramBudgetMb ?? '—'} MiB <small class="cc-src-tag">${esc(t('Measured'))}</small>`)
    : na()
  const physDedicatedText = w?.adapterVramDedicatedMb != null
    ? `${w.adapterVramDedicatedMb} MiB <small class="cc-src-tag">${esc(t('Measured'))}</small>`
    : state.hardware?.vramBytes
      ? `${Math.round(state.hardware.vramBytes / (1024 * 1024))} MiB <small class="cc-src-tag">Hardware</small>`
      : na()
  const legacyPoolText = (w?.titlePoolUsedMb != null || w?.vramPeakMb != null)
    ? `${w.titlePoolUsedMb ?? w.vramPeakMb} / ${w.titlePoolBudgetMb ?? w.vramBudgetMinMb ?? '—'} MiB <small class="cc-src-tag hist">Title pool</small>`
    : na()
  const streamingStatusText = w
    ? esc(streamingStatus(w.streamLateResources ?? w.lateResources, w.streamMissingResources ?? w.missingResources, w.pendingTextureUpgrades))
    : na()
  const xefgCountsText = w && (w.xefgPresents != null || w.xefgUntagged != null || w.xefgPauses != null || w.xefgFailed != null || w.xefgTelemetryDrops != null)
    ? `${w.xefgPresents ?? '—'} presents · ${w.xefgShownValidPresents ?? '—'} shown-valid · ${w.xefgInvalidStatus ?? '—'} invalid · ${w.xefgUntagged ?? '—'} untagged · ${w.xefgPauses ?? '—'} pauses · ${w.xefgFailed ?? '—'} failed · ${w.xefgTelemetryDrops ?? '—'} drops <small class="cc-src-tag">${esc(t('Measured'))}</small>`
    : na()
  const xefgSleepText = w && (w.xefgSleepMs != null || w.xefgSleepMaxMs != null)
    ? `${w.xefgSleepMs != null ? w.xefgSleepMs.toFixed(2) : '—'} / ${w.xefgSleepMaxMs != null ? w.xefgSleepMaxMs.toFixed(2) : '—'} ms <small class="cc-src-tag">${esc(t('Measured'))}</small>`
    : na()
  const xefgStateText = w && (w.xefgLastEnabled != null || w.xefgLastResult != null)
    ? `enabled=${w.xefgLastEnabled == null ? 'unknown' : String(w.xefgLastEnabled)} · result=${w.xefgLastResult ?? 'unknown'}`
    : na()
  const effectivePhase = w?.phase ?? w?.windowPhase ?? null
  const phaseTag = effectivePhase && effectivePhase !== 'unknown'
    ? `<code>${esc(effectivePhase)}</code>`
    : `<span class="cc-na">Unknown (pause state unobserved)</span>`
  const flowSummaryText = w && (w.flowOwner != null || w.flowDeadlineMs != null || w.flowSpikeActive != null)
    ? `owner=${esc(w.flowOwner ?? 'unknown')} · deadline=${w.flowDeadlineMs != null ? `${w.flowDeadlineMs.toFixed(2)} ms` : 'unknown'} · spike=${w.flowSpikeActive == null ? 'unknown' : String(w.flowSpikeActive)}`
    : na()
  const streamSummaryText = w && (w.streamReadAvgMs != null || w.streamQOldestMs != null || w.streamLateResources != null || w.streamMissingResources != null)
    ? `read ${w.streamReadAvgMs != null ? `${w.streamReadAvgMs.toFixed(2)} ms` : '—'} · q_oldest ${w.streamQOldestMs != null ? `${w.streamQOldestMs} ms` : '—'} · late ${w.streamLateResources ?? '—'} · missing ${w.streamMissingResources ?? '—'}`
    : na()
  const presentedFpsVal = w?.presentedFps ?? w?.displayedFps ?? null

  const authority = resolveEffectiveControllerAuthority(runtimePrefs)
  const gpuTimingConfidence = !w
    ? na()
    : w.gpuExecMode === "disabled"
      ? "Disabled"
      : gpuIncomplete
        ? `<small class="cc-src-tag warn">Incomplete</small> (dropped/out-of-window/unaligned)`
        : (w.gpuExecSpanCount ?? 0) > 0 && coverageInfo.valid
          ? `${esc(coverageInfo.text)} (${esc(w.gpuExecMode ?? "list_span_approx")})`
          : na()
  const summaryRows = w ? [
    metricRow(t('Native FPS'), Number.isFinite(w.nativeFps) ? measuredOrHist(`${w.nativeFps.toFixed(1)} <small class="cc-src-tag">${esc(t('Measured'))}</small>`) : na()),
    metricRow(t('Generated FPS'), w.generatedFps != null ? measuredOrHist(`${w.generatedFps.toFixed(1)} <small class="cc-src-tag est">Derived</small>`) : na()),
    metricRow('Displayed / Presented FPS', presentedFpsVal != null ? measuredOrHist(`${presentedFpsVal.toFixed(1)} <small class="cc-src-tag est">Derived</small>`) : na()),
    metricRow(t('Frame Time (p50 / p95 / p99)'), framePctText),
    metricRow('DXGI Adapter VRAM (Used / Budget)', dxgiAdapterText),
    metricRow('Physical Dedicated VRAM', physDedicatedText),
    metricRow('Shared GPU Memory (NON_LOCAL)', taggedMb(w.sharedGpuMemMb, 'measured')),
    metricRow('RAM / Commit Free Min', `${w.ramFreeMinMb != null ? `${w.ramFreeMinMb} MiB` : '—'} / ${w.commitFreeMinMb != null ? `${w.commitFreeMinMb} MiB` : '—'}`),
    metricRow('Streaming Status', streamingStatusText),
    metricRow(t('Bottleneck'), w.bottleneck === 'Unavailable' ? na() : esc(w.bottleneck)),
  ].join('') : ''

  const detailRows = w ? [
    metricRow('1% / 0.1% Low FPS', lowFpsText),
    metricRow('Average Frame Time', avgFrameText),
    metricRow(t('Max / Jitter'), maxJitterText),
    metricRow(t('Hitches (>50 / >100 / >250 ms)'), `${w.stalls50} / ${w.stalls100} / ${w.stalls250}`),
    metricRow('Dominant Spike Cause', w.dominantSpikeCause ? esc(w.dominantSpikeCause) : na()),
    metricRow('Window Phase / Event Tag', phaseTag),
    metricRow('Frame Pacing (Requested / Effective)', `<code>${esc(reqPacingMode)}</code> · ${effectivePacingTag}`),
    metricRow('EXJIN Flow (Owner / Deadline / Spike)', flowSummaryText),
    metricRow('Title Pool (Used / Budget — NOT DXGI)', legacyPoolText),
    metricRow('Internal Pool Allocations (Tracked)', taggedMb(w.internalVramMb, 'measured')),
    metricRow('Process Working Set / Commit', `${w.processWorkingSetMb != null ? `${w.processWorkingSetMb} MiB` : '—'} / ${w.processCommitMb != null ? `${w.processCommitMb} MiB` : '—'}`),
    metricRow('XeSS FG PresentStatus (raw counts)', xefgCountsText),
    metricRow('XeLL Sleep (avg / max)', xefgSleepText),
    metricRow('XeSS FG Last State / Result', xefgStateText),
    metricRow('CPU Inline / Sleep / Close Delay', (w.thinInlineMs != null || w.thinSleepMs != null || w.thinCloseMs != null)
      ? `${w.thinInlineMs != null ? w.thinInlineMs.toFixed(2) : '—'} / ${w.thinSleepMs != null ? w.thinSleepMs.toFixed(2) : '—'} / ${w.thinCloseMs != null ? w.thinCloseMs.toFixed(2) : '—'} ms <small class="cc-src-tag">${esc(t('Measured'))}</small>`
      : na()),
    metricRow('CPU Prep / PSO Wait', (w.prepMs != null || w.psoWaitMs != null)
      ? `${w.prepMs != null ? w.prepMs.toFixed(2) : '—'} / ${w.psoWaitMs != null ? w.psoWaitMs.toFixed(2) : '—'} ms <small class="cc-src-tag">${esc(t('Measured'))}</small>`
      : na()),
    metricRow('Graphics Exec (GPU)', execTag(w.gpuExecMs)),
    metricRow('Compute Exec (GPU)', execTag(w.computeExecMs)),
    metricRow('GPU Timing Confidence', gpuTimingConfidence),
    metricRow('GPU Span Coverage / Mode', `${gpuSpanDetail}${w.gpuExecOutOfWindowSpans != null ? ` · ${w.gpuExecOutOfWindowSpans} out-of-window` : ''}${w.gpuExecMode ? ` · <code>${esc(w.gpuExecMode)}</code>` : ''}${w.gpuExecAlignment ? ` (${esc(w.gpuExecAlignment)})` : ''}`),
    metricRow('GPU Fence Wait', w.gpuWaitMs != null ? `${msOrNa(w.gpuWaitMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow('Presentation Wait', w.presentMs != null ? `${msOrNa(w.presentMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow('Residency Wait (Window)', w.residencyMs != null ? `${msOrNa(w.residencyMs, 2)} <small class="cc-src-tag">${esc(t('Measured'))}</small>` : na()),
    metricRow(t('FG Overhead (Actual)'), taggedMb(w.fgMeasuredOverheadMb, 'measured')),
    metricRow(t('FG Reserve (Budget)'), taggedMb(w.fgReservedBudgetMb, 'estimated')),
    metricRow(t('Pressure Max / Raises / Recoveries'), `${w.pressureMax} / ${w.raises} / ${w.recoveries}`),
    metricRow('Dropped / Pulse Overhead', `${w.droppedSamples ?? '—'} / ${w.pulseOverheadUs != null ? `${w.pulseOverheadUs} µs` : '—'}`),
    metricRow('RAM Preload Skips / Recoveries', w.preloadRamSkipped != null || w.preloadRamRecoveries != null ? `${w.preloadRamSkipped ?? '—'} / ${w.preloadRamRecoveries ?? '—'}` : na()),
    metricRow('Demand pipeline stalls / worst (session)', w.demandPsoStalls != null ? `${w.demandPsoStalls} / ${w.demandPsoMaxMs ?? '—'} ms` : na()),
    metricRow('Storage read average / max (session)', w.storageReadAvgMs != null ? `${w.storageReadAvgMs.toFixed(2)} / ${w.storageReadMaxMs?.toFixed(2) ?? '—'} ms` : na()),
    metricRow('Streaming window (EXJIN Stream)', streamSummaryText),
    metricRow('GPU residency (n · avg / max)', residencyText),
    metricRow('Late / missing / churn resources', (w.lateResources != null || w.missingResources != null || w.residencyChurn != null) ? `${w.lateResources ?? '—'} / ${w.missingResources ?? '—'} / ${w.residencyChurn ?? '—'}` : na()),
    metricRow('Storage queue / oldest wait', w.storageQueueWaiting != null ? `${w.storageQueueWaiting} / ${w.storageQueueOldestMs ?? '—'} ms` : na()),
    metricRow('Pending texture uploads', w.pendingTextureUpgrades != null ? String(w.pendingTextureUpgrades) : na()),
    metricRow('Geometry uploads (session)', w.geometryUploadedMb != null ? `${w.geometryUploadedMb.toFixed(2)} MiB` : na()),
    metricRow('FG Backend / Mode', `${esc(frameGenerationStatus(w.fgBackend, w.fgMult, w.xefgLastEnabled))} · ${w.advisoryMode ? esc(w.advisoryMode) : na()}`),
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
      ${telemetrySnap?.translationProfileDistrusted ? `<div class="cc-banner warn" role="status">Translation-profile distrust active${telemetrySnap.translationDistrustSignature ? ` (<code>${esc(telemetrySnap.translationDistrustSignature)}</code>)` : ''}: runtime is using source-bound shader cache keys.</div>` : ''}
      ${telemetrySnap?.isStale ? `<div class="cc-banner warn" role="status">${tx('Stale session (older than 1 hour)')}</div>` : ''}
      ${flaggedCount > 0 ? `<div class="cc-banner warn" role="status">Window hygiene: ${reproCount} reproducible · ${flaggedCount} flagged (startup / loading / mixed / low-sample / duplicate / overlapping).</div>` : ''}
      ${w && (w.nativeFps < 24 || (w.presentMs != null && w.presentMs >= 10) || (w.ramFreeMinMb != null && w.ramFreeMinMb <= 1024)) ? `
        <div class="cc-banner warn" role="status">
          ${[
            w.nativeFps < 24 ? `Low native FPS (${w.nativeFps.toFixed(1)}): check pacing before enabling Frame Generation.` : '',
            w.presentMs != null && w.presentMs >= 10 ? `Elevated presentation wait (${w.presentMs.toFixed(2)} ms).` : '',
            w.ramFreeMinMb != null && w.ramFreeMinMb <= 1024 ? `Critical physical RAM headroom (${w.ramFreeMinMb} MiB free).` : '',
          ].filter(Boolean).join(' ')}
        </div>` : ''}
      ${historyChart.html}
      ${w ? `<div class="cc-grid">${summaryRows}</div>`
        : `<div class="cc-empty">No telemetry loaded yet. Enable EXJIN Pulse telemetry in Advanced Test Settings to record diagnostics.</div>`}
      ${w ? `
      <details class="cc-details">
        <summary>Detailed diagnostics &amp; raw counters</summary>
        <div class="cc-prov-row" aria-label="Data provenance legend">
          <span>Provenance:</span>
          <small class="cc-src-tag">Measured</small>
          <small class="cc-src-tag est">Derived / Est.</small>
          <small class="cc-src-tag hist">Historical</small>
          <small class="cc-src-tag warn">Incomplete</small>
          <span class="cc-na">Unavailable</span>
        </div>
        <p class="cc-muted">Window: <code>${esc(w.windowKind ?? 'unverified-boundaries')}</code>${w.windowId ? ` · ID: <code>${esc(w.windowId)}</code>` : ''} · Samples: ${w.sampleCount ?? w.frames}${w.startFrame != null && w.endFrame != null ? ` · Frames ${w.startFrame}–${w.endFrame}` : ''}${w.buildFingerprint ? ` · Build: <code>${esc(w.buildFingerprint)}</code>` : ''}${w.sessionId ? ` · Session: <code>${esc(w.sessionId)}</code>` : ''}${telemetrySnap?.latestSettingsAckSeq != null ? ` · Ack seq: <code>${telemetrySnap.latestSettingsAckSeq}</code>` : ''}</p>
        ${telemetrySnap?.telemetryVersion ? `<p class="cc-muted">Format: <code>${esc(telemetrySnap.telemetryVersion)}</code>${w.schemaVersion != null ? ` (schema v${w.schemaVersion})` : ''} · Source: ${esc(telemetrySnap.sourceFile ?? 'unknown')} · ${telemetrySnap.windowCount} window(s)${(telemetrySnap.staleSessionWindowsDropped ?? 0) > 0 ? ` · ${telemetrySnap.staleSessionWindowsDropped} stale session dropped` : ''}${(telemetrySnap.outOfOrderAckWindows ?? 0) > 0 ? ` · ${telemetrySnap.outOfOrderAckWindows} out-of-order ack` : ''}</p>` : ''}
        <div class="cc-grid">${detailRows}</div>
        ${(() => {
          const acks = telemetrySnap?.latestSettingsAck ?? w?.settingsAck
          const entries = acks ? Object.entries(acks) : []
          if (!entries.length) {
            return telemetrySnap?.telemetryActive === false
              ? `<p class="cc-muted">Runtime settings acknowledgments withheld (<code>telemetry_active=false</code>).</p>`
              : ''
          }
          const byState: Record<string, number> = {}
          for (const [, a] of entries) {
            byState[a.state] = (byState[a.state] ?? 0) + 1
          }
          const summary = Object.entries(byState).map(([st, n]) => `${st}: ${n}`).join(' · ')
          return `<div class="cc-readback" aria-label="Runtime settings acknowledgments">
            <p class="cc-muted"><strong>Settings ack (${entries.length}${telemetrySnap?.latestSettingsAckSeq != null ? `, seq ${telemetrySnap.latestSettingsAckSeq}` : ''}):</strong> ${esc(summary)}</p>
            ${entries.slice(0, 18).map(([k, a]) => `<div class="cc-change-row"><code>${esc(k)}</code><span><code>${esc(a.value)}</code> · <small class="cc-src-tag${a.state === 'effective' || a.state === 'applied' ? '' : a.state === 'unsupported' ? ' warn' : ' hist'}">${esc(a.state)}</small></span></div>`).join('')}
          </div>`
        })()}
        <p class="cc-muted">Nonzero shared GPU memory (NON_LOCAL) alone is not proof of VRAM overflow. Title pool (<code>title_pool_used_mb</code> / <code>vram_peak_mb</code>) reflects internal pool readings, not DXGI adapter memory. Generated and Displayed/Presented FPS are derived strictly from measured XeSS <code>PresentStatus</code> ratios when active.</p>
        ${Array.isArray(w.appliedActions) && w.appliedActions.length ? `<p class="cc-muted">Applied actions: <code>${esc(w.appliedActions.join(', '))}</code>${w.appliedActions.includes('empty_heaps_queued') ? ' (note: <code>empty_heaps_queued</code> = offered to async release queue, not yet proven freed; <code>scratch_arenas_released</code> = dropped immediately)' : ''}</p>` : ''}
      </details>` : ''}
      ${busy ? `<p class="cc-muted">Diagnostics export becomes available once the game has stopped.</p>` : ''}
    </div>
    <div class="cc-card cc-readonly-summary">
      <div class="cc-card-head">
        <h3>Runtime Test Configuration</h3>
        <button type="button" class="btn sm primary" id="cc-open-advanced-test" data-cc-action="open-advanced-test">Open Advanced Test Settings</button>
      </div>
      <p class="cc-muted">Control Center is read-only. Manage telemetry, GPU timestamps, frame pacing mode, streaming policy, adaptive policy, PC buffer heap, command-list translation, and upcoming lighting/weather/time settings on the dedicated <strong>Advanced Test Settings</strong> page.</p>
      <div class="cc-grid">
        ${metricRow('Telemetry (EXJIN_TELEMETRY)', `${runtimePrefs.telemetryEnabled ? '1 (On, next launch)' : '0 (Off, default)'}${runtimePrefs.telemetryEnabled && runtimePrefs.gpuTimestamps !== true ? ' · timestamps off' : ''}`)}
        ${metricRow('Effective Runtime Authority', `<code>EXJIN_MODE=${esc(authority.controllerMode)}</code> · policy: <code>${esc(authority.policyMode)}</code> · tel: <code>${authority.telemetryActive ? '1' : '0'}</code>`)}
        ${metricRow('Adaptive Policy', `<code>${esc(runtimePrefs.adaptivePolicy)}</code> · ${effectivePolicyTag}`)}
        ${metricRow('Frame Pacing Mode', `<code>${esc(reqPacingMode)}</code> · ${effectivePacingTag}`)}
        ${metricRow('Stream Policy / Heap / Trans.', `<code>${esc(runtimePrefs.streamPolicy ?? 'baseline')}</code> / <code>${esc(runtimePrefs.pcHeapMb ?? 'auto')}</code> / <code>${esc(runtimePrefs.translationMode ?? 'inherit')}</code>`)}
      </div>
      ${authority.controllerMode !== 'off' && !authority.telemetryActive ? `<p class="cc-muted">Note: <code>EXJIN_MODE=${esc(authority.controllerMode)}</code> runs background controllers while <code>EXJIN_TELEMETRY=0</code> suppresses logs and GPU timestamps.</p>` : ''}
    </div>`
}

function renderValidatorBody(): string {
  const report = validateConfiguration({
    values: state.values,
    launch: state.config.launch,
    hardware: state.hardware,
    activeRun: isBusyProcess(),
    runtimePrefs,
    runtimeAck: telemetrySnap && !telemetrySnap.isStale ? telemetrySnap.latestSettingsAck ?? undefined : undefined,
    runtimeAckSessionId: telemetrySnap?.activeSessionId ?? null,
    activeSessionId: telemetrySnap?.latest?.sessionId ?? telemetrySnap?.activeSessionId ?? null,
    runtimeAckSeq: telemetrySnap?.latestSettingsAckSeq ?? null,
    telemetryActive: telemetrySnap?.telemetryActive ?? null,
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
        ${report.readback.map(r => `
          <div class="cc-change-row">
            <code>${esc(r.key)}</code>
            <span><strong>${esc(r.saved)}</strong> → <code>${esc(r.effective)}</code> · <small>${esc(r.timing)} · ${esc(r.source)}</small>${r.note ? `<small class="cc-muted"> · ${esc(r.note)}</small>` : ''}</span>
          </div>`).join('')}
      </div>
    </div>`
}

function renderCachesBody(): string {
  const busy = isBusyProcess() || state.updateInstalling
  const health = cacheReport ? assessCacheHealth(cacheReport.buckets, cacheReport.skippedLinks) : null
  const prepLabel = state.process?.kind === 'shaders' && state.process.active ? 'Preparing shaders…'
    : state.process?.active ? 'Game running (cleanup locked)'
      : state.updateInstalling ? 'Updating (cleanup locked)'
        : 'Idle'
  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>${tx('Shader & Cache Center')}</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Scan caches')}</button>
      </div>
      ${telemetrySnap?.translationProfileDistrusted ? `
        <div class="cc-banner warn" role="status">
          <strong>Translation-profile distrust:</strong> runtime detected a previously distrusted translation profile${telemetrySnap.translationDistrustSignature ? ` (<code>${esc(telemetrySnap.translationDistrustSignature)}</code>)` : ''} and uses source-bound cache keys. Deduplicated warnings do <strong>not</strong> mean distrust is repaired.
        </div>` : ''}
      ${health ? `
        <div class="cc-banner ${health.status === 'attention' ? 'warn' : health.status === 'healthy' ? 'ok' : ''}" role="status">
          <strong>Cache health: ${esc(health.status)}</strong> — ${esc(health.headline)}
        </div>
        ${health.explanations.length ? `<ul class="cc-list">${health.explanations.map(e => `<li>${esc(e)}</li>`).join('')}</ul>` : ''}` : ''}
      ${cacheReport ? `
        <div class="cc-grid">
          ${metricRow('Preparation Status', esc(prepLabel))}
          ${metricRow(t('Total'), esc(formatCacheSize(cacheReport.totalBytes)))}
          ${metricRow(t('Shader Cache'), esc(formatCacheSize(cacheReport.shaderBytes)))}
          ${metricRow(t('Pipeline Cache'), esc(formatCacheSize(cacheReport.pipelineBytes)))}
          ${metricRow('DirectStorage', esc(formatCacheSize(cacheReport.directStorageBytes)))}
          ${metricRow(t('Image Cache'), esc(formatCacheSize(cacheReport.imageBytes)))}
          ${metricRow(t('Streaming Cache'), esc(formatCacheSize(cacheReport.streamingBytes)))}
          ${metricRow(t('Temporary'), esc(formatCacheSize(cacheReport.temporaryBytes)))}
          ${metricRow(t('Protected'), esc(formatCacheSize(cacheReport.protectedBytes)))}
          ${metricRow('Compatible / Unknown / Incompatible', health ? `${esc(formatCacheSize(health.compatibleBytes))} / ${esc(formatCacheSize(health.unknownBytes))} / ${esc(formatCacheSize(health.incompatibleBytes))}` : na())}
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
  const busy = isBusyProcess() || state.modsBusy || state.updateInstalling
  const nativeMods = Array.isArray(modList?.mods) ? modList.mods : []
  const visePlugins = Array.isArray(modList?.vise?.plugins) ? modList.vise!.plugins : []
  const viseScripts = Array.isArray(modList?.vise?.scripts) ? modList.vise!.scripts : []
  const defaultFolderPath = modList?.folders?.find(f => f.default)?.path ?? ''
  const health = analyzeModHealth(modList ?? undefined, !!state.config.launch.disableNativeMods)
  const manifestNote = modPreview?.manifestJson && modManifest
    ? `${modManifest.name} v${modManifest.version} (${modManifest.category}, loader: ${modManifest.requiredLoader})`
    : modPreview?.manifestJson
      ? 'Manifest found (invalid or incomplete JSON)'
      : 'None embedded'
  const previewValid = modPreview != null
    && modPreview.archiveSafe
    && modPreview.errors.length === 0
    && modPreview.destinationKind === modDestKind

  return `
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Local Mod Manager</h3>
        <button type="button" class="btn sm ghost" data-cc-action="refresh">${tx('Refresh')}</button>
      </div>
      <p class="cc-muted">Independent local management for user-supplied files and packages — no external catalog API or API key required. Security preview is required before every import and re-validated in Rust.</p>
      <div class="cc-field">
        <label for="cc-mod-dest">Target loader directory</label>
        <select class="input" id="cc-mod-dest" ${busy ? 'disabled' : ''}>
          <option value="default"${modDestKind === 'default' ? ' selected' : ''}>Default native mods/ (.dll, .asi, stored-only .zip)</option>
          <option value="extra"${modDestKind === 'extra' ? ' selected' : ''}>Extra configured mods folder (.dll, .asi, stored-only .zip)</option>
          <option value="vise-plugin"${modDestKind === 'vise-plugin' ? ' selected' : ''}>VISE plugins/ (.asi)</option>
          <option value="vise-script"${modDestKind === 'vise-script' ? ' selected' : ''}>VISE scripts/ (.luau, verified .luau .zip)</option>
        </select>
      </div>
      <div class="cc-field">
        <label>Source file (.dll, .asi, .luau, .zip)</label>
        <div class="cc-btn-row">
          <input class="input" id="cc-mod-path" type="text" value="${esc(modPath)}" placeholder="Choose a local mod file…" readonly>
          <button type="button" class="btn sm" data-cc-action="pick-mod" ${busy ? 'disabled' : ''}>${tx('Browse')}</button>
          <button type="button" class="btn sm" data-cc-action="preview-mod" ${busy || !modPath ? 'disabled' : ''}>Preview</button>
        </div>
      </div>
      ${modPreview ? `
        <div class="cc-card">
          <div class="cc-card-head">
            <h4>Installation Preview</h4>
            <span class="cc-badge ${modPreview.errors.length || !modPreview.archiveSafe ? 'bad' : modPreview.installMode === 'stored-only' || modPreview.warnings.length ? 'warn' : 'ok'}">
              ${modPreview.errors.length || !modPreview.archiveSafe ? 'Blocked' : modPreview.installMode === 'stored-only' ? 'stored-only' : modPreview.installMode}
            </span>
          </div>
          <div class="cc-grid">
            ${metricRow('File', esc(modPreview.fileName))}
            ${metricRow('Destination', esc(modPreview.destinationKind))}
            ${metricRow('Install Mode', esc(modPreview.installMode))}
            ${metricRow('Size', esc(formatCacheSize(modPreview.sizeBytes)))}
            ${metricRow('SHA-256', `<code>${esc(modPreview.sha256.slice(0, 16))}…</code>`)}
            ${metricRow('Conflict', modPreview.conflictExists ? 'Existing file found' : 'None')}
            ${metricRow('Manifest', esc(manifestNote))}
            ${modPreview.modKind === 'archive' ? metricRow('Archive Layout / Entries', `${esc(modPreview.archiveLayout)} · ${modPreview.archiveEntryCount} (${esc(formatCacheSize(modPreview.archiveUncompressedBytes))})`) : ''}
          </div>
          ${modPreview.errors.length ? `<ul class="cc-list">${modPreview.errors.map(e => `<li>${esc(e)}</li>`).join('')}</ul>` : ''}
          ${modPreview.warnings.length ? `<ul class="cc-list">${modPreview.warnings.map(w => `<li>${esc(w)}</li>`).join('')}</ul>` : ''}
        </div>` : `<p class="cc-muted">Run <strong>Preview</strong> first to verify SHA-256, destination compatibility, and archive safety before importing.</p>`}
      <div class="cc-field">
        <label for="cc-mod-hash">Expected SHA-256 (optional extra check)</label>
        <input class="input" id="cc-mod-hash" type="text" value="${esc(modExpectedHash)}" placeholder="64-character hex digest">
      </div>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-consent" ${modConsent ? 'checked' : ''} ${busy || !previewValid ? 'disabled' : ''}>
        <span>I reviewed the preview and authorize importing this file (never auto-executed).</span>
      </label>
      <label class="cc-check">
        <input type="checkbox" id="cc-mod-overwrite" ${modOverwrite ? 'checked' : ''} ${busy || !previewValid ? 'disabled' : ''}>
        <span>Allow replacing an existing regular file with the same filename.</span>
      </label>
      <div class="cc-actions">
        <button type="button" class="btn sm primary" data-cc-action="import-mod" ${busy || !modPath || !previewValid || !modConsent ? 'disabled' : ''}>${tx('Import local mod')}</button>
      </div>
    </div>
    <div class="cc-card">
      <div class="cc-card-head">
        <h3>Installed Local Mods</h3>
        <span class="cc-badge ${health.conflictCount > 0 ? 'bad' : health.issues.length ? 'warn' : 'ok'}">
          ${health.enabledCount} enabled · ${health.disabledCount} disabled · ${visePlugins.length} plugin(s) · ${viseScripts.length} script(s)
        </span>
      </div>
      ${health.issues.length ? `<ul class="cc-list">${health.issues.slice(0, 6).map(i => `<li><strong>${esc(i.code)}:</strong> ${esc(i.diagnostic)}</li>`).join('')}</ul>` : ''}
      ${nativeMods.length || visePlugins.length || viseScripts.length ? `
        <div class="cc-readback">
          ${nativeMods.map(m => {
            const folderKind: ModDestinationKind = m.folder === defaultFolderPath ? 'default' : 'extra'
            return `
            <div class="cc-change-row">
              <span><strong>${esc(m.name)}</strong> · <small>${folderKind} · ${m.enabled ? 'Enabled' : 'Disabled'}${m.conflict ? ' · Conflict' : ''}${m.shadowed ? ' · Shadowed' : ''}</small></span>
              <span class="cc-btn-row">
                <button type="button" class="btn sm ghost" data-cc-toggle-mod="${esc(m.path)}" data-cc-next-enabled="${m.enabled ? 'false' : 'true'}" ${busy ? 'disabled' : ''}>${m.enabled ? 'Disable' : 'Enable'}</button>
                <button type="button" class="btn sm ghost" data-cc-uninstall-path="${esc(m.path)}" data-cc-uninstall-kind="${folderKind}" data-cc-uninstall-label="${esc(`${m.name} (${folderKind})`)}" ${busy ? 'disabled' : ''}>Uninstall</button>
              </span>
            </div>`
          }).join('')}
          ${visePlugins.map(p => `
            <div class="cc-change-row">
              <span><strong>${esc(p.name)}</strong> · <small>vise-plugin · ${p.enabled ? 'Enabled' : 'Disabled'}${p.conflict ? ' · Conflict' : ''}</small></span>
              <span class="cc-btn-row">
                <button type="button" class="btn sm ghost" data-cc-toggle-vise="plugin" data-cc-vise-name="${esc(p.name)}" data-cc-next-enabled="${p.enabled ? 'false' : 'true'}" ${busy ? 'disabled' : ''}>${p.enabled ? 'Disable' : 'Enable'}</button>
                <button type="button" class="btn sm ghost" data-cc-uninstall-path="${esc((p as { path?: string }).path ?? '')}" data-cc-uninstall-kind="vise-plugin" data-cc-uninstall-label="${esc(`${p.name} (vise-plugin)`)}" ${busy || !(p as { path?: string }).path ? 'disabled' : ''}>Uninstall</button>
              </span>
            </div>`).join('')}
          ${viseScripts.map(s => `
            <div class="cc-change-row">
              <span><strong>${esc(s.name)}</strong> · <small>vise-script · ${s.enabled ? 'Enabled' : 'Disabled'}${s.conflict ? ' · Conflict' : ''}</small></span>
              <span class="cc-btn-row">
                <button type="button" class="btn sm ghost" data-cc-toggle-vise="script" data-cc-vise-name="${esc(s.name)}" data-cc-next-enabled="${s.enabled ? 'false' : 'true'}" ${busy ? 'disabled' : ''}>${s.enabled ? 'Disable' : 'Enable'}</button>
                <button type="button" class="btn sm ghost" data-cc-uninstall-path="${esc((s as { path?: string }).path ?? '')}" data-cc-uninstall-kind="vise-script" data-cc-uninstall-label="${esc(`${s.name} (vise-script)`)}" ${busy || !(s as { path?: string }).path ? 'disabled' : ''}>Uninstall</button>
              </span>
            </div>`).join('')}
        </div>
        ${modUninstallTarget ? `
          <div class="cc-banner warn" role="alert">
            Confirm permanently removing <code>${esc(modUninstallTarget.label)}</code>?
            <div class="cc-btn-row" style="margin-top:8px">
              <button type="button" class="btn sm primary" data-cc-action="confirm-uninstall-mod">Confirm uninstall</button>
              <button type="button" class="btn sm ghost" data-cc-action="cancel-uninstall-mod">Cancel</button>
            </div>
          </div>` : ''}` : `<p class="cc-muted">No local mods detected in the configured loader directories.</p>`}
      <p class="cc-muted">Plugin compatibility: future weather and time-control plugins require verified, authorized runtime interfaces; no nonfunctional in-game controls are exposed.</p>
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
      <p class="cc-muted">Channel status: <strong>Stable only</strong>. Beta channel opt-in is not yet wired to the backend updater and will remain pinned to Stable releases on <code>Jin990/EXJIN</code>.</p>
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
      const [snap, tel, prefs] = await Promise.all([
        invoke<SystemAdvisorSnapshot>('exjin_system_snapshot'),
        invoke<SessionTelemetrySnapshot>('exjin_read_session_telemetry').catch(() => null),
        invoke<ExjinRuntimePrefs>('exjin_get_runtime_prefs'),
      ])
      snapshot = snap
      runtimePrefs = prefs
      telemetrySnap = tel
    } else if (activeTab === 'telemetry' || activeTab === 'validator') {
      const [tel, prefs] = await Promise.all([
        invoke<SessionTelemetrySnapshot>('exjin_read_session_telemetry').catch(() => null),
        invoke<ExjinRuntimePrefs>('exjin_get_runtime_prefs'),
      ])
      telemetrySnap = tel
      runtimePrefs = prefs
    } else if (activeTab === 'caches') {
      cacheReport = await invoke<CacheScanReport>('exjin_scan_caches')
    } else if (activeTab === 'mods') {
      modList = await invoke<ModList>('list_mods', { config: state.config })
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
  if (action === 'real-fps-936p' || action === 'real-fps-720p') {
    if (isBusyProcess() || state.editingProfile || state.hardwarePending || !state.settingsLoaded || state.savingCount > 0) return
    const plan = realFpsProfile(action === 'real-fps-720p' ? '720p' : '936p')
    if (!plan.available) return
    const saved = await applyPreset({ launch: plan.launch, settings: plan.settings }, 'Real FPS profile')
    if (saved) {
      statusLine = 'Saved FPS profile. Restart the game to apply the output resolution; actual FPS requires gameplay measurement.'
      setNotice(statusLine)
    } else lastError = 'FPS profile was not saved.'
    paintControlCenter()
    return
  }
  if (action === 'apply-advisor') {
    const rec = buildAdvisorRecommendation(
      state.hardware,
      state.values,
      state.config.launch,
      snapshot?.memory.ramTotalBytes ?? null,
      buildAdvisorContext(),
    )
    if (!rec) return
    const ok = await applyConfirmedRecommendation(rec, true, async proposed => {
      await saveTitleSettingsBatch(proposed)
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
  if (action === 'open-advanced-test') {
    closeControlCenter(false)
    window.dispatchEvent(new CustomEvent('exjin:navigate-tab', { detail: { tab: 'AdvancedTest' } }))
    return
  }
  if (action === 'export-diag') {
    const advisorRec = buildAdvisorRecommendation(
      state.hardware,
      state.values,
      state.config.launch,
      snapshot?.memory.ramTotalBytes ?? null,
      buildAdvisorContext(),
    )
    const latest = telemetrySnap?.latest
    const payload = JSON.stringify({
      schema: 'exjin.diagnostics.v2',
      appVersion: state.boot.appVersion,
      consoleProfile: state.config.launch.console,
      resolution: state.config.launch.resolution,
      hardware: snapshot ? {
        ...snapshot,
        cacheStorage: snapshot.cacheStorage ? {
          totalBytes: snapshot.cacheStorage.totalBytes,
          freeBytes: snapshot.cacheStorage.freeBytes,
        } : null,
        gameStorage: snapshot.gameStorage ? {
          totalBytes: snapshot.gameStorage.totalBytes,
          freeBytes: snapshot.gameStorage.freeBytes,
        } : null,
      } : null,
      advisorEvidence: advisorRec ? {
        tier: advisorRec.tier,
        ramTier: advisorRec.ramTier,
        budgetSource: advisorRec.budgetSource,
        evidence: advisorRec.evidence,
        evidenceSources: advisorRec.evidenceSources,
        pacingRecommendations: advisorRec.pacingRecommendations,
      } : null,
      telemetryWindowHygiene: telemetrySnap ? {
        isStale: telemetrySnap.isStale,
        windowCount: telemetrySnap.windowCount,
        reproducibleWindowCount: telemetrySnap.reproducibleWindowCount ?? null,
        flaggedWindowCount: telemetrySnap.flaggedWindowCount ?? null,
        translationProfileDistrusted: !!telemetrySnap.translationProfileDistrusted,
        windowKind: latest?.windowKind ?? null,
        windowPhase: latest?.windowPhase ?? null,
        buildFingerprint: latest?.buildFingerprint ?? null,
        sessionId: latest?.sessionId ?? null,
        timingIncomplete: latest?.timingIncomplete ?? null,
      } : null,
      memorySeparation: latest ? {
        adapterVramDedicatedMb: latest.adapterVramDedicatedMb ?? null,
        adapterVramUsedMb: latest.adapterVramUsedMb ?? null,
        adapterVramBudgetMb: latest.adapterVramBudgetMb ?? null,
        titlePoolUsedMb: latest.titlePoolUsedMb ?? null,
        titlePoolBudgetMb: latest.titlePoolBudgetMb ?? null,
        legacyPoolVramPeakMb: latest.vramPeakMb ?? null,
        legacyPoolVramBudgetMb: latest.vramBudgetMinMb ?? null,
        internalTrackedVramMb: latest.internalVramMb ?? null,
        sharedGpuMemNonLocalMb: latest.sharedGpuMemMb ?? null,
      } : null,
      xefgPresentStatus: latest ? {
        presents: latest.xefgPresents ?? null,
        shownValidPresents: latest.xefgShownValidPresents ?? null,
        invalidStatus: latest.xefgInvalidStatus ?? null,
        telemetryDrops: latest.xefgTelemetryDrops ?? null,
        untagged: latest.xefgUntagged ?? null,
        pauses: latest.xefgPauses ?? null,
        failed: latest.xefgFailed ?? null,
        sleepAvgMs: latest.xefgSleepMs ?? null,
        sleepMaxMs: latest.xefgSleepMaxMs ?? null,
        lastResult: latest.xefgLastResult ?? null,
        lastEnabled: latest.xefgLastEnabled ?? null,
        derivedGeneratedFps: latest.generatedFps ?? null,
        derivedDisplayedFps: latest.displayedFps ?? null,
        derivedPresentedFps: latest.presentedFps ?? null,
      } : null,
      gpuSpanDrops: latest ? {
        alignment: latest.gpuExecAlignment ?? null,
        overflowDrops: latest.gpuExecOverflowDrops ?? null,
        contentionDrops: latest.gpuExecContentionDrops ?? null,
        skippedLists: latest.gpuExecSkippedLists ?? null,
        outOfWindowSpans: latest.gpuExecOutOfWindowSpans ?? null,
        totalDroppedSpans: latest.gpuExecDroppedSpans ?? null,
      } : null,
      flowScheduler: latest ? {
        owner: latest.flowOwner ?? null,
        deadlineMs: latest.flowDeadlineMs ?? null,
        spikeActive: latest.flowSpikeActive ?? null,
      } : null,
      streamSummary: latest ? {
        readAvgMs: latest.streamReadAvgMs ?? null,
        queueOldestMs: latest.streamQOldestMs ?? null,
        lateResources: latest.streamLateResources ?? null,
        missingResources: latest.streamMissingResources ?? null,
      } : null,
      lightingContract: LIGHTING_CONTRACT.map(c => ({ id: c.id, status: c.status, runtimeKey: c.runtimeKey })),
      runtimePrefs,
      effectiveControllerAuthority: resolveEffectiveControllerAuthority(runtimePrefs),
      runtimeSettingsAck: telemetrySnap ? {
        telemetryActive: telemetrySnap.telemetryActive ?? null,
        policyMode: telemetrySnap.policyMode ?? null,
        activeBuildFingerprint: telemetrySnap.activeBuildFingerprint ?? null,
        activeSessionId: telemetrySnap.activeSessionId ?? null,
        settingsAckSeq: telemetrySnap.latestSettingsAckSeq ?? null,
        staleSessionWindowsDropped: telemetrySnap.staleSessionWindowsDropped ?? 0,
        outOfOrderAckWindows: telemetrySnap.outOfOrderAckWindows ?? 0,
        acks: telemetrySnap.latestSettingsAck ?? null,
      } : null,
      settingsReadback: validateConfiguration({
        values: state.values,
        launch: state.config.launch,
        hardware: state.hardware,
        activeRun: isBusyProcess(),
        runtimePrefs,
        runtimeAck: telemetrySnap && !telemetrySnap.isStale ? telemetrySnap.latestSettingsAck ?? undefined : undefined,
        runtimeAckSessionId: telemetrySnap?.activeSessionId ?? null,
        activeSessionId: telemetrySnap?.latest?.sessionId ?? telemetrySnap?.activeSessionId ?? null,
        runtimeAckSeq: telemetrySnap?.latestSettingsAckSeq ?? null,
        telemetryActive: telemetrySnap?.telemetryActive ?? null,
      }).readback,
      telemetry: telemetrySnap,
      settings: state.values,
    }, null, 2)
    try {
      const saved = await invoke<boolean>('exjin_export_diagnostics_bundle', {
        suggestedName: `exjin-diagnostics-v${state.boot.appVersion}.json`,
        content: payload,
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
      resetModPreviewState()
      paintControlCenter()
    }
    return
  }
  if (action === 'preview-mod') {
    if (!modPath) return
    const reqPath = modPath
    const reqDest = modDestKind
    const seq = ++modPreviewSeq
    modPreview = null
    modManifest = null
    modConsent = false
    modOverwrite = false
    paintControlCenter()
    try {
      const preview = await invoke<LocalModPreview>('exjin_preview_local_mod', {
        sourcePath: reqPath,
        destinationKind: reqDest,
        useExtraModsDir: reqDest === 'extra',
      })
      // Discard stale async preview results if source or destination changed while waiting.
      if (seq !== modPreviewSeq || modPath !== reqPath || modDestKind !== reqDest) return
      modPreview = preview
      if (preview.manifestJson) {
        const parsed = parseModManifest(preview.manifestJson)
        modManifest = parsed.manifest
        preview.warnings.push(...parsed.warnings)
        preview.errors.push(...parsed.errors)
      } else {
        modManifest = null
      }
      statusLine = preview.archiveSafe && !preview.errors.length
        ? `Preview ready for ${preview.fileName} (${preview.installMode}, SHA-256 ${preview.sha256.slice(0, 12)}…).`
        : ''
      if (preview.errors.length) lastError = preview.errors[0]
    } catch (err) {
      if (seq !== modPreviewSeq) return
      lastError = String(err)
      modPreview = null
      modManifest = null
    }
    paintControlCenter()
    return
  }
  if (action === 'import-mod') {
    if (!modPreview || !modPreview.archiveSafe || modPreview.errors.length || modPreview.destinationKind !== modDestKind) {
      lastError = 'Run a passing security preview for the selected file and destination before importing.'
      paintControlCenter()
      return
    }
    try {
      const res = await invoke<LocalModImportResult>('exjin_import_local_mod', {
        request: {
          sourcePath: modPath,
          destinationKind: modDestKind,
          useExtraModsDir: modDestKind === 'extra',
          previewSha256: modPreview.sha256,
          previewSizeBytes: modPreview.sizeBytes,
          previewDestinationKind: modPreview.destinationKind,
          expectedSha256: modExpectedHash.trim() || null,
          userConfirmed: modConsent,
          overwriteConfirmed: modOverwrite,
        },
      })
      statusLine = `Processed ${res.fileName} (${res.modKind}, ${formatCacheSize(res.sizeBytes)}, SHA-256 ${res.sha256.slice(0, 12)}…). ${res.activationNote}`
      modPath = ''
      resetModPreviewState()
      modList = await invoke<ModList>('list_mods', { config: state.config }).catch(() => modList)
    } catch (err) {
      lastError = String(err)
    }
    paintControlCenter()
    return
  }
  if (action === 'cancel-uninstall-mod') {
    modUninstallTarget = null
    paintControlCenter()
    return
  }
  if (action === 'confirm-uninstall-mod') {
    const target = modUninstallTarget
    modUninstallTarget = null
    if (!target) return
    try {
      const res = await invoke<{ fileName: string }>('exjin_uninstall_local_mod', {
        targetPath: target.path,
        folderKind: target.folderKind,
        confirmed: true,
      })
      statusLine = `Uninstalled ${res.fileName} from ${target.folderKind}.`
      modList = await invoke<ModList>('list_mods', { config: state.config }).catch(() => modList)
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
      modUninstallTarget = null
      void refreshActive()
    }
  })
  host.querySelectorAll<HTMLButtonElement>('[data-cc-action]').forEach(btn => {
    btn.onclick = () => { void runControlCenterAction(btn.dataset.ccAction!) }
  })
  host.querySelectorAll<HTMLButtonElement>('[data-cc-toggle-mod]').forEach(btn => {
    btn.onclick = async () => {
      lastError = ''
      statusLine = ''
      const modPathAttr = btn.dataset.ccToggleMod!
      const enabled = btn.dataset.ccNextEnabled === 'true'
      try {
        await invoke('toggle_mod', { config: state.config, path: modPathAttr, enabled })
        modList = await invoke<ModList>('list_mods', { config: state.config })
        statusLine = `${enabled ? 'Enabled' : 'Disabled'} native mod.`
      } catch (err) {
        lastError = String(err)
      }
      paintControlCenter()
    }
  })
  host.querySelectorAll<HTMLButtonElement>('[data-cc-toggle-vise]').forEach(btn => {
    btn.onclick = async () => {
      lastError = ''
      statusLine = ''
      const kind = btn.dataset.ccToggleVise!
      const name = btn.dataset.ccViseName!
      const enabled = btn.dataset.ccNextEnabled === 'true'
      try {
        await invoke('toggle_vise_item', { config: state.config, kind, name, enabled })
        modList = await invoke<ModList>('list_mods', { config: state.config })
        statusLine = `${enabled ? 'Enabled' : 'Disabled'} VISE ${kind} ${name}.`
      } catch (err) {
        lastError = String(err)
      }
      paintControlCenter()
    }
  })
  host.querySelectorAll<HTMLButtonElement>('[data-cc-uninstall-path]').forEach(btn => {
    btn.onclick = () => {
      const path = btn.dataset.ccUninstallPath ?? ''
      const folderKind = (btn.dataset.ccUninstallKind ?? 'default') as ModDestinationKind
      const label = btn.dataset.ccUninstallLabel ?? path
      if (!path) return
      modUninstallTarget = { path, folderKind, label }
      paintControlCenter()
    }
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
  const modDest = el<HTMLSelectElement>('cc-mod-dest')
  if (modDest) modDest.onchange = () => {
    modDestKind = modDest.value as ModDestinationKind
    resetModPreviewState()
    paintControlCenter()
  }
  const hashInput = el<HTMLInputElement>('cc-mod-hash')
  if (hashInput) hashInput.oninput = () => { modExpectedHash = hashInput.value }
  const modCons = el<HTMLInputElement>('cc-mod-consent')
  if (modCons) modCons.onchange = () => { modConsent = modCons.checked; paintControlCenter() }
  const modOver = el<HTMLInputElement>('cc-mod-overwrite')
  if (modOver) modOver.onchange = () => { modOverwrite = modOver.checked }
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
