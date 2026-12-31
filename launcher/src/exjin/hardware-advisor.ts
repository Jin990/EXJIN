// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Pure hardware capability & VRAM budget advisor. Never auto-applies changes,
// never counts shared system RAM as dedicated VRAM, and distinguishes tested
// baselines from untested starting points.

import type { Hardware, LaunchOptions, Values } from '../types'

// Preserve explicit lower scene-density settings when recommending performance tiers.
export function capDensity(current: string | undefined, ceiling: string): string {
  if (current == null || !/^\d+(?:\.\d+)?%$/.test(current) || !/^\d+(?:\.\d+)?%$/.test(ceiling)) return ceiling
  return Number(current.slice(0, -1)) < Number(ceiling.slice(0, -1)) ? current : ceiling
}

export type GpuVendor = 'nvidia' | 'amd' | 'intel' | 'unknown'
export type VramTierLabel = 'unknown' | '4 GB' | '6 GB' | '8 GB' | '10–12 GB' | '16 GB+'
export type RamTierLabel = 'unknown' | '< 16 GB' | '16 GB' | '32 GB+'
export type EvidenceLevel = 'owner-control-baseline' | 'untested-starting-point' | 'unknown'
export type BudgetSource = 'driver-reported' | 'estimated-reserve' | 'unavailable'

export interface TelemetryAdvisorEvidence {
  isStale?: boolean
  windowKind?: string
  timingIncomplete?: boolean
  gpuExecOverflowDrops?: number | null
  gpuExecOutOfWindowSpans?: number | null
  gpuExecMode?: string | null
  startupLikely?: boolean
  lowSampleCount?: boolean
  duplicateWindow?: boolean
  overlappingWindow?: boolean
  buildFingerprint?: string | null
  expectedBuildFingerprint?: string | null
  sessionId?: string | null
  sameSession?: boolean | null
  activeProfile?: string | null
  configuredProfile?: string | null
  nativeFps?: number | null
  avgMs?: number | null
  p50Ms?: number | null
  p95Ms?: number | null
  p99Ms?: number | null
  maxMs?: number | null
  jitterMs?: number | null
  stalls50?: number | null
  stalls100?: number | null
  stalls250?: number | null
  low1Fps?: number | null
  low01Fps?: number | null
  gpuWaitMs?: number | null
  presentMs?: number | null
  thinInlineMs?: number | null
  thinSleepMs?: number | null
  fgMult?: number | null
  bottleneck?: string | null
  vramPeakMb?: number | null
  vramBudgetMinMb?: number | null
  sharedGpuMemMb?: number | null
  sharedGpuBudgetMb?: number | null
  ramFreeMinMb?: number | null
  commitFreeMinMb?: number | null
  processCommitMb?: number | null
  fgMeasuredOverheadMb?: number | null
  fgReservedBudgetMb?: number | null
  demandPsoStalls?: number | null
  lateResources?: number | null
  missingResources?: number | null
  residencyChurn?: number | null
  storageQueueWaiting?: number | null
  dominantSpikeCause?: string | null
  windowPhase?: string | null
  framePacingEffective?: string | null
  internalVramMb?: number | null
  // MK 8164eb6 true DXGI adapter-wide LOCAL VRAM usage, budget, and physical dedicated capacity
  adapterVramUsedMb?: number | null
  adapterVramBudgetMb?: number | null
  adapterVramDedicatedMb?: number | null
  // Auto Optimization 2.0 (v0.1.15): optional GPU utilization & split reclaim action honesty
  gpuUtilPct?: number | null
  appliedActions?: string[] | null
}

export interface CpuWorkerAdvice {
  recommendedSubrenderWorkers: number | null
  shaderPrepHint: string
  basis: string
  advisoryOnly: true
}

export interface VramTierGuidance {
  tier: Exclude<VramTierLabel, 'unknown'>
  presetId: AdvisorRecommendation['presetId']
  consoleHint: 'series-s' | 'series-x'
  evidence: EvidenceLevel
  summary: string
}

export interface AdvisorEvidenceSources {
  vramBudget: 'measured' | 'estimated' | 'unavailable'
  telemetry: 'measured' | 'historical' | 'mismatched' | 'stale' | 'incomplete' | 'unavailable'
  fgOverhead: 'measured' | 'reserved-estimate' | 'unavailable'
}

export interface AdvisorContext {
  driverBudgetBytes?: number | null
  commitPressurePct?: number | null
  hybridCpu?: boolean | null
  pCores?: number | null
  eCores?: number | null
  telemetry?: TelemetryAdvisorEvidence | null
}

export interface HardwareCapabilities {
  vendor: GpuVendor
  arch: Hardware['arch']
  gpuName: string
  driverVersion: string
  dedicatedVramBytes: number
  dedicatedVramGiB: number
  estimatedUsableBudgetGiB: number
  reservedOsEstimateGiB: number
  budgetSource: BudgetSource
  logicalCores: number
  systemRamBytes: number | null
  ramTier: RamTierLabel
  hybridHint: boolean
  supportsDlss: boolean
  supportsDlssNativeFg: boolean
  supportsDlssUnlockerFg: boolean
  supportsRayReconstruction: boolean
  supportsReflex: boolean
  supportsFrameWarp: boolean
  supportsFsr: boolean
  supportsXess: boolean
  supportsXessMultiFg: boolean
}

export interface SettingChangePreview {
  key: string
  current: string
  proposed: string
  reason: string
}

export interface AdvisorRecommendation {
  tier: VramTierLabel
  ramTier: RamTierLabel
  budgetSource: BudgetSource
  estimatedBudgetGiB: number
  presetId: 'max-fps' | 'performance' | 'rtx-6gb' | 'balanced' | 'quality' | 'ultra-quality'
  consoleHint: 'series-s' | 'series-x'
  evidence: EvidenceLevel
  evidenceSources: AdvisorEvidenceSources
  cpuWorkerAdvice: CpuWorkerAdvice
  measuredFindings: string[]
  pacingRecommendations: string[]
  requiresConfirmation: true
  preservesProfile: true
  summary: string
  warnings: string[]
  proposedSettings: Values
  changes: SettingChangePreview[]
}

export const VRAM_TIER_GUIDANCE: readonly VramTierGuidance[] = [
  {
    tier: '4 GB',
    presetId: 'max-fps',
    consoleHint: 'series-s',
    evidence: 'untested-starting-point',
    summary: 'Conservative Series S baseline; keep Frame Generation off unless measured headroom exists.',
  },
  {
    tier: '6 GB',
    presetId: 'rtx-6gb',
    consoleHint: 'series-s',
    evidence: 'owner-control-baseline',
    summary: 'Derived from RTX 3050 6 GB owner control baseline (untested on RTX 4050 and other 6 GB GPUs).',
  },
  {
    tier: '8 GB',
    presetId: 'balanced',
    consoleHint: 'series-s',
    evidence: 'untested-starting-point',
    summary: 'Series S provides headroom; Series X or FG may tighten VRAM at 1440p/4K.',
  },
  {
    tier: '10–12 GB',
    presetId: 'quality',
    consoleHint: 'series-x',
    evidence: 'untested-starting-point',
    summary: 'Verify driver-reported budget with Ray Reconstruction, FG, or 4K output.',
  },
  {
    tier: '16 GB+',
    presetId: 'ultra-quality',
    consoleHint: 'series-x',
    evidence: 'untested-starting-point',
    summary: 'High-VRAM starting point; unverified until measured on target hardware.',
  },
]

const GIB = 2 ** 30

export function detectGpuVendor(hw: Hardware | undefined): GpuVendor {
  if (!hw) return 'unknown'
  if (hw.vendorId === 0x10de || ['turing', 'ampere', 'ada', 'blackwell'].includes(hw.arch)) return 'nvidia'
  if (hw.vendorId === 0x1002 || hw.arch.startsWith('rdna')) return 'amd'
  if (hw.vendorId === 0x8086 || hw.arch === 'arc') return 'intel'
  const name = (hw.gpu ?? '').toLowerCase()
  if (/nvidia|geforce|\brtx\b|\bgtx\b/.test(name)) return 'nvidia'
  if (/\bamd\b|radeon|\brx\s?\d/.test(name)) return 'amd'
  if (/\bintel\b|\barc\b|iris|uhd/.test(name)) return 'intel'
  return 'unknown'
}

function estimateReserveGiB(dedicatedGiB: number): number {
  if (dedicatedGiB <= 0) return 0
  const mib = dedicatedGiB * 1024
  const reserveMib = Math.max(960, Math.min(1600, Math.floor(mib * 0.12)))
  return reserveMib / 1024
}

export function classifyRamTier(ramBytes: number | null): RamTierLabel {
  if (ramBytes == null || !Number.isFinite(ramBytes) || ramBytes <= 0) return 'unknown'
  const gib = ramBytes / GIB
  if (gib < 14) return '< 16 GB'
  if (gib < 28) return '16 GB'
  return '32 GB+'
}

function parseOutputPixels(resolution: string | undefined): number | null {
  if (!resolution) return null
  const m = resolution.match(/(\d{3,5})\s*[x×]\s*(\d{3,5})/i)
  if (!m) return null
  const w = Number(m[1])
  const h = Number(m[2])
  return Number.isFinite(w) && Number.isFinite(h) && w > 0 && h > 0 ? w * h : null
}

export function analyzeHardwareCapabilities(
  hw: Hardware | undefined,
  ramBytes: number | null = null,
  driverBudgetBytes: number | null = null,
): HardwareCapabilities {
  const vendor = detectGpuVendor(hw)
  const arch = hw?.arch ?? 'unknown'
  const dedicatedBytes = Math.max(0, Number.isFinite(hw?.vramBytes) ? hw!.vramBytes! : 0)
  const dedicatedGiB = dedicatedBytes / GIB
  const hasDriverBudget = driverBudgetBytes != null && Number.isFinite(driverBudgetBytes) && driverBudgetBytes > 0
  const reserveGiB = hasDriverBudget
    ? Math.max(0, dedicatedGiB - driverBudgetBytes! / GIB)
    : estimateReserveGiB(dedicatedGiB)
  const usableGiB = hasDriverBudget
    ? driverBudgetBytes! / GIB
    : Math.max(0, dedicatedGiB - reserveGiB)
  const budgetSource: BudgetSource = dedicatedGiB <= 0
    ? 'unavailable'
    : hasDriverBudget
      ? 'driver-reported'
      : 'estimated-reserve'
  const nvidia = vendor === 'nvidia'
  const rtx = nvidia && ['turing', 'ampere', 'ada', 'blackwell'].includes(arch)
  const name = hw?.gpu ?? ''
  const hybridHint = /laptop|mobile|max-q/i.test(name)
  const cleanRam = ramBytes != null && Number.isFinite(ramBytes) && ramBytes > 0 ? ramBytes : null

  return {
    vendor,
    arch,
    gpuName: name || 'Not detected',
    driverVersion: hw?.driverVersion ?? '',
    dedicatedVramBytes: dedicatedBytes,
    dedicatedVramGiB: Number(dedicatedGiB.toFixed(2)),
    estimatedUsableBudgetGiB: Number(usableGiB.toFixed(2)),
    reservedOsEstimateGiB: Number(reserveGiB.toFixed(2)),
    budgetSource,
    logicalCores: hw?.logicalCores ?? 0,
    systemRamBytes: cleanRam,
    ramTier: classifyRamTier(cleanRam),
    hybridHint,
    supportsDlss: rtx,
    supportsDlssNativeFg: nvidia && ['ada', 'blackwell'].includes(arch),
    supportsDlssUnlockerFg: nvidia && ['turing', 'ampere'].includes(arch),
    supportsRayReconstruction: rtx,
    supportsReflex: nvidia,
    supportsFrameWarp: rtx,
    supportsFsr: vendor !== 'unknown',
    supportsXess: vendor !== 'unknown',
    supportsXessMultiFg: vendor === 'intel' && arch === 'arc',
  }
}

export function classifyVramTier(dedicatedVramGiB: number): VramTierLabel {
  if (!Number.isFinite(dedicatedVramGiB) || dedicatedVramGiB <= 0) return 'unknown'
  if (dedicatedVramGiB < 5) return '4 GB'
  if (dedicatedVramGiB < 7.5) return '6 GB'
  if (dedicatedVramGiB < 9.5) return '8 GB'
  if (dedicatedVramGiB < 15.5) return '10–12 GB'
  return '16 GB+'
}

function presetValuesForTier(
  tier: VramTierLabel,
  caps: HardwareCapabilities,
): { presetId: AdvisorRecommendation['presetId']; consoleHint: 'series-s' | 'series-x'; settings: Values; evidence: EvidenceLevel; summary: string } {
  const upscaler = caps.supportsDlss ? 'dlss' : caps.supportsFsr ? 'fsr' : 'default'
  switch (tier) {
    case '4 GB':
      return {
        presetId: 'max-fps',
        consoleHint: 'series-s',
        evidence: 'untested-starting-point',
        summary: 'Untested conservative starting point for 4 GB dedicated VRAM. Pair with Series S and keep Frame Generation off unless measured headroom exists.',
        settings: {
          upscaler, upscaler_mode: 'performance', texture_detail: '2 levels down',
          texture_sharpness: 'sharp', anisotropic_filtering: 'off',
          draw_scale: '50%', crowd_density: '40%', traffic_density: '40%',
        },
      }
    case '6 GB': {
      const is3050 = caps.vendor === 'nvidia' && /\b3050\b/.test(caps.gpuName)
      const is4050 = caps.vendor === 'nvidia' && /\b4050\b/.test(caps.gpuName)
      return {
        presetId: 'rtx-6gb',
        consoleHint: 'series-s',
        evidence: is3050 ? 'owner-control-baseline' : 'untested-starting-point',
        summary: is3050
          ? '6 GB VRAM starting point derived from the RTX 3050 6 GB owner control baseline. Leaves console, Frame Generation, and advanced overrides untouched.'
          : is4050
            ? 'Untested 6 GB starting point for RTX 4050 (Ada architecture). Native DLSS FG is hardware-capable but still adds VRAM overhead on 6 GB — validate headroom before enabling.'
            : '6 GB VRAM starting point derived from the RTX 3050 6 GB control baseline (untested on this GPU). Leaves console, Frame Generation, and advanced overrides untouched.',
        settings: {
          upscaler, upscaler_mode: 'performance', texture_detail: '1 level down',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '60%', crowd_density: '25%', traffic_density: '25%',
        },
      }
    }
    case '8 GB':
      return {
        presetId: 'balanced',
        consoleHint: 'series-s',
        evidence: 'untested-starting-point',
        summary: 'Untested starting point for 8 GB dedicated VRAM. Series S provides headroom; Series X or Frame Generation may tighten VRAM at 1440p/4K output.',
        settings: {
          upscaler, upscaler_mode: 'quality', texture_detail: 'full',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '100%', crowd_density: '75%', traffic_density: '75%',
        },
      }
    case '10–12 GB':
      return {
        presetId: 'quality',
        consoleHint: 'series-x',
        evidence: 'untested-starting-point',
        summary: 'Untested starting point for 10–12 GB dedicated VRAM. Verify driver-reported budget when enabling Ray Reconstruction, Frame Generation, or 4K output.',
        settings: {
          upscaler, upscaler_mode: 'quality', texture_detail: 'full',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '100%', crowd_density: '100%', traffic_density: '100%',
        },
      }
    default:
      return {
        presetId: 'ultra-quality',
        consoleHint: 'series-x',
        evidence: 'untested-starting-point',
        summary: 'Untested starting point for 16 GB+ dedicated VRAM. Higher settings remain unverified until measured on target hardware.',
        settings: {
          upscaler, upscaler_mode: 'ultra quality', texture_detail: 'full',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '100%', crowd_density: '125%', traffic_density: '125%',
        },
      }
  }
}

export function computeCpuWorkerAdvice(
  logicalCores: number,
  ramTier: RamTierLabel,
  hybridCpu?: boolean | null,
  pCores?: number | null,
  eCores?: number | null,
): CpuWorkerAdvice {
  if (!Number.isFinite(logicalCores) || logicalCores <= 0) {
    return {
      recommendedSubrenderWorkers: null,
      shaderPrepHint: 'Unavailable until logical core count is detected.',
      basis: 'CPU topology unavailable',
      advisoryOnly: true,
    }
  }
  const hasPE = !!hybridCpu && pCores != null && pCores > 0
  const baseWorkers = hasPE
    ? Math.max(1, Math.min(4, Math.floor(pCores! / 2)))
    : Math.max(1, Math.min(4, Math.floor(logicalCores / 4)))
  const workers = ramTier === '< 16 GB' ? Math.min(2, baseWorkers) : baseWorkers
  const basis = hasPE
    ? `${pCores}P / ${eCores ?? 0}E hybrid (${logicalCores} logical), RAM ${ramTier}`
    : `${logicalCores} logical cores, RAM ${ramTier}`
  const shaderPrepHint = ramTier === '< 16 GB'
    ? 'Keep Balanced/Conservative shader preparation to limit commit spikes on <14 GB RAM.'
    : hasPE
      ? 'Prefer P-core-friendly worker counts and minimize background apps during shader prep.'
      : 'Default Balanced shader preparation fits this core count.'
  return {
    recommendedSubrenderWorkers: workers,
    shaderPrepHint,
    basis,
    advisoryOnly: true,
  }
}

function cleanFinite(val: number | null | undefined, min = 0, max = Number.MAX_SAFE_INTEGER): number | null {
  if (val == null || !Number.isFinite(val) || val < min || val > max) return null
  return val
}

export function buildAdvisorRecommendation(
  hw: Hardware | undefined,
  currentValues: Values,
  launch: Partial<LaunchOptions>,
  ramBytes: number | null = null,
  context: AdvisorContext = {},
): AdvisorRecommendation | null {
  const tel = context.telemetry ?? null
  const dxgiBudgetMb = cleanFinite(tel?.adapterVramBudgetMb, 1, 1024 * 1024)
  const legacyPoolBudgetMb = cleanFinite(tel?.vramBudgetMinMb, 1, 1024 * 1024)
  const telBudgetMb = dxgiBudgetMb
  const buildMismatch = !!(
    tel?.buildFingerprint
    && tel.expectedBuildFingerprint
    && tel.buildFingerprint !== tel.expectedBuildFingerprint
  )
  const profileMismatch = !!(
    tel?.activeProfile
    && tel.configuredProfile
    && tel.activeProfile !== tel.configuredProfile
  )
  const isHistorical = !!tel && (tel.isStale || tel.sameSession === false)
  const nonGameplayPhase = tel?.windowPhase != null
    && ['settings_transition', 'loading', 'pause', 'menu', 'mixed'].includes(tel.windowPhase.toLowerCase())
  const isInvalidWindow = !!tel && (
    tel.startupLikely
    || tel.lowSampleCount
    || tel.duplicateWindow
    || tel.overlappingWindow
    || nonGameplayPhase
    || (tel.windowKind != null && !['disjoint', 'independent'].includes(tel.windowKind))
  )
  // The DXGI and OS memory samples are independent from incomplete GPU timestamps.
  // Still reject stale, wrong-build, wrong-profile or invalid/duplicated windows.
  const canTrustCurrentMemory = !!tel && !isHistorical && !buildMismatch && !profileMismatch && !isInvalidWindow
  const canTrustAsCurrent = canTrustCurrentMemory && !tel?.timingIncomplete

  const telBudgetBytes = canTrustCurrentMemory && telBudgetMb != null
    ? telBudgetMb * 1024 * 1024
    : null
  const effectiveDriverBudget = cleanFinite(context.driverBudgetBytes, 1) ?? telBudgetBytes
  const caps = analyzeHardwareCapabilities(hw, ramBytes, effectiveDriverBudget)
  const tier = classifyVramTier(caps.dedicatedVramGiB)
  if (tier === 'unknown') return null

  const base = presetValuesForTier(tier, caps)
  if (tier === '4 GB' || tier === '6 GB') {
    for (const key of ['crowd_density', 'traffic_density'] as const) {
      base.settings[key] = capDensity(currentValues[key], base.settings[key])
    }
  }
  const warnings: string[] = []
  const measuredFindings: string[] = []
  const pacingRecommendations: string[] = []
  const cpuWorkerAdvice = computeCpuWorkerAdvice(
    caps.logicalCores,
    caps.ramTier,
    context.hybridCpu,
    context.pCores,
    context.eCores,
  )

  const fgActive = Boolean(currentValues.frame_generation && !['default', 'off'].includes(currentValues.frame_generation))
  const frameRateRaw = currentValues.frame_rate ?? 'default'
  const frameRateCap = /^\d+$/.test(frameRateRaw) ? Number(frameRateRaw) : null
  const framePacingVal = currentValues.frame_pacing ?? 'default'
  const vsyncVal = currentValues.vsync ?? 'default'
  const reflexVal = currentValues.reflex ?? 'default'

  if (caps.hybridHint) {
    warnings.push('Laptop/hybrid GPU detected: verify the dedicated GPU is active and monitor thermal/power limits.')
  }
  if (context.hybridCpu) {
    const coreDetail = context.pCores != null && context.eCores != null ? ` (${context.pCores}P / ${context.eCores}E)` : ''
    warnings.push(`Hybrid P/E CPU topology detected${coreDetail}: keep background apps light and monitor frame pacing variance during shader or streaming work.`)
  }
  if (caps.ramTier === '< 16 GB') {
    warnings.push('Less than 14 GB system RAM reported: shader preparation worker count may be throttled automatically and commit headroom can tighten quickly.')
  } else if (caps.ramTier === '16 GB') {
    warnings.push('16 GB system RAM detected: adequate for typical play, but close heavy browser/IDE apps to preserve commit headroom compared with 32 GB+ systems.')
  }
  const commitPct = cleanFinite(context.commitPressurePct, 0, 100)
  if (commitPct != null && commitPct >= 80) {
    warnings.push(`High system commit pressure (${commitPct.toFixed(1)}%): reduce background memory usage before enabling Frame Generation or high texture budgets.`)
    pacingRecommendations.push('Memory pressure: commit pressure is >= 80% — close background apps before testing Frame Generation or larger buffer heaps.')
  }
  if (caps.budgetSource === 'driver-reported' && caps.estimatedUsableBudgetGiB > 0 && caps.estimatedUsableBudgetGiB < caps.dedicatedVramGiB * 0.85) {
    warnings.push(`Driver-reported GPU budget (${caps.estimatedUsableBudgetGiB.toFixed(2)} GiB) is below 85% of dedicated VRAM (${caps.dedicatedVramGiB.toFixed(2)} GiB); other apps or OS reservations are reducing headroom.`)
  }

  // Configuration-based FPS limiter / sync conflict advice (never auto-applied).
  if (frameRateCap != null && frameRateCap > 0 && vsyncVal === 'on' && (reflexVal === 'on' || reflexVal === 'boost')) {
    pacingRecommendations.push(`Conflicting FPS limiters: frame_rate (${frameRateCap}), vsync (on), and reflex (${reflexVal}) are all active — compare with a single primary cap to reduce pacing jitter.`)
  }
  if (frameRateCap != null && frameRateCap > 0 && framePacingVal === 'off') {
    pacingRecommendations.push(`FPS cap (${frameRateCap}) is active with Smooth frame pacing Off — re-enabling frame_pacing (default) can reduce alternating short/long frames.`)
  }
  if (fgActive && frameRateCap != null && frameRateCap > 0 && frameRateCap <= 40) {
    pacingRecommendations.push(`Low FPS cap (${frameRateCap}) paired with Frame Generation — capping native frames this low can hurt input latency and artifact stability.`)
  }

  let telemetrySource: AdvisorEvidenceSources['telemetry'] = 'unavailable'
  let fgOverheadSource: AdvisorEvidenceSources['fgOverhead'] = 'unavailable'
  if (tel) {
    const nativeFps = cleanFinite(tel.nativeFps, 0, 1000)
    const avgMs = cleanFinite(tel.avgMs, 0, 60_000)
    const p50Ms = cleanFinite(tel.p50Ms, 0, 60_000)
    const p95Ms = cleanFinite(tel.p95Ms, 0, 60_000)
    const p99Ms = cleanFinite(tel.p99Ms, 0, 60_000)
    const jitterMs = cleanFinite(tel.jitterMs, 0, 60_000)
    const stalls100 = cleanFinite(tel.stalls100, 0)
    const stalls250 = cleanFinite(tel.stalls250, 0)
    const low1Fps = cleanFinite(tel.low1Fps, 0, 1000)
    const gpuWaitMs = cleanFinite(tel.gpuWaitMs, 0, 60_000)
    const presentMs = cleanFinite(tel.presentMs, 0, 60_000)
    const dxgiUsedMb = cleanFinite(tel.adapterVramUsedMb, 0, 1024 * 1024)
    const vramPeakMb = cleanFinite(tel.vramPeakMb, 0, 1024 * 1024)
    const sharedGpuMemMb = cleanFinite(tel.sharedGpuMemMb, 0, 1024 * 1024)
    const sharedGpuBudgetMb = cleanFinite(tel.sharedGpuBudgetMb, 1, 1024 * 1024)
    const ramFreeMinMb = cleanFinite(tel.ramFreeMinMb, 0, 1024 * 1024)
    const commitFreeMinMb = cleanFinite(tel.commitFreeMinMb, 0, 4 * 1024 * 1024)
    const processCommitMb = cleanFinite(tel.processCommitMb, 0, 4 * 1024 * 1024)
    const fgMeasured = cleanFinite(tel.fgMeasuredOverheadMb, 0, 1024 * 1024)
    const fgReserved = cleanFinite(tel.fgReservedBudgetMb, 0, 1024 * 1024)
    const psoStalls = cleanFinite(tel.demandPsoStalls, 0)
    const lateRes = cleanFinite(tel.lateResources, 0)
    const missingRes = cleanFinite(tel.missingResources, 0)
    const churnRes = cleanFinite(tel.residencyChurn, 0)

    if (tel.isStale) {
      telemetrySource = 'stale'
      measuredFindings.push('Latest telemetry is stale (older than 1 hour) — treated as historical context only.')
    } else if (buildMismatch || profileMismatch) {
      telemetrySource = 'mismatched'
      if (buildMismatch) {
        measuredFindings.push(`Telemetry build (${tel.buildFingerprint}) does not match current build (${tel.expectedBuildFingerprint}) — excluded from active advice.`)
      }
      if (profileMismatch) {
        measuredFindings.push(`Telemetry profile (${tel.activeProfile}) differs from configured profile (${tel.configuredProfile}) — excluded from active advice.`)
      }
    } else if (tel.sameSession === false) {
      telemetrySource = 'historical'
      measuredFindings.push('Telemetry belongs to a prior session — shown for historical reference only.')
    } else if (tel.timingIncomplete || isInvalidWindow) {
      telemetrySource = 'incomplete'
      measuredFindings.push('Latest window is incomplete/warmup/low-sample or unverified — avoid treating execution figures as exact gameplay baselines.')
    } else if (nativeFps != null || dxgiUsedMb != null || vramPeakMb != null || sharedGpuMemMb != null) {
      telemetrySource = 'measured'
    }

    if (canTrustCurrentMemory && tel.timingIncomplete) {
      const overflow = cleanFinite(tel.gpuExecOverflowDrops, 0)
      const unaligned = cleanFinite(tel.gpuExecOutOfWindowSpans, 0)
      if (tel.gpuExecMode !== 'disabled' && ((overflow ?? 0) > 0 || (unaligned ?? 0) > 0)) {
        measuredFindings.push(`GPU timestamp capture incomplete: ${overflow ?? 'unknown'} overflow drops, ${unaligned ?? 'unknown'} out-of-window spans. Execution timing is not a reliable bottleneck measurement.`)
        pacingRecommendations.push('For a controlled low-overhead benchmark, keep Pulse telemetry On but turn GPU execution timestamps Off, restart, and repeat the same route. This isolates query overhead without changing graphics.')
      }
      if (dxgiUsedMb != null && telBudgetMb != null && telBudgetMb > 0 && dxgiUsedMb >= telBudgetMb * 0.96) {
        measuredFindings.push(`Current DXGI sample: ${dxgiUsedMb} MiB used / ${telBudgetMb} MiB budget. GPU timing is incomplete, but local memory pressure is independently measured.`)
        pacingRecommendations.push('Local VRAM is near or over budget: compare identical scenes with FG Off before changing texture or draw-distance quality.')
      }
      if (ramFreeMinMb != null && ramFreeMinMb < 2048) {
        measuredFindings.push(`Current OS sample: only ${ramFreeMinMb} MiB available physical RAM. GPU timing is incomplete, but host memory pressure is independently measured.`)
        pacingRecommendations.push('Low physical RAM: avoid speculative background work and verify memory headroom before changing quality settings.')
      }
    }
    if (canTrustAsCurrent) {
      const highFrameTime = (avgMs != null && avgMs >= 33.3) || (p50Ms != null && p50Ms >= 33.3) || (nativeFps != null && nativeFps < 30)
      if (nativeFps != null && nativeFps < 24) {
        measuredFindings.push(`Measured native FPS is ${nativeFps.toFixed(1)} (< 24): stabilize native pacing before enabling Frame Generation.`)
        pacingRecommendations.push(`High frame time (native FPS ${nativeFps.toFixed(1)}): confirm driver/GPU clock state and review the recommended tier settings manually before enabling Frame Generation (never lowered automatically).`)
      } else if (highFrameTime) {
        const refMs = avgMs ?? p50Ms ?? (nativeFps != null && nativeFps > 0 ? 1000 / nativeFps : null)
        pacingRecommendations.push(`High frame time${refMs != null ? ` (${refMs.toFixed(1)} ms${avgMs == null && p50Ms == null ? ' est.' : ' measured'})` : ''}: native rate is below 30 FPS — review upscaler mode, draw distance, or densities manually without enabling experimental flags.`)
      }

      const p99Ratio = p50Ms != null && p50Ms > 0 && p99Ms != null ? p99Ms / p50Ms : null
      const p95Ratio = p50Ms != null && p50Ms > 0 && p95Ms != null ? p95Ms / p50Ms : null
      const lowRatio = nativeFps != null && nativeFps > 0 && low1Fps != null ? low1Fps / nativeFps : null
      const unstablePacing = (p99Ratio != null && p99Ratio >= 1.8)
        || (p95Ratio != null && p95Ratio >= 1.45)
        || (jitterMs != null && jitterMs >= 6)
        || (stalls100 != null && stalls100 > 0)
        || (stalls250 != null && stalls250 > 0)
        || (lowRatio != null && lowRatio < 0.55)
      if (p99Ms != null && p99Ms >= 50) {
        measuredFindings.push(`Measured p99 frame time reached ${p99Ms.toFixed(1)} ms (hitch/pacing pressure).`)
      }
      if (unstablePacing) {
        const reasons: string[] = []
        if (p99Ratio != null && p99Ratio >= 1.8) reasons.push(`p99/p50=${p99Ratio.toFixed(2)}×`)
        if (p95Ratio != null && p95Ratio >= 1.45 && !(p99Ratio != null && p99Ratio >= 1.8)) reasons.push(`p95/p50=${p95Ratio.toFixed(2)}×`)
        if (jitterMs != null && jitterMs >= 6) reasons.push(`jitter=${jitterMs.toFixed(1)} ms`)
        if ((stalls100 ?? 0) > 0 || (stalls250 ?? 0) > 0) reasons.push(`hitches(>100/>250ms)=${stalls100 ?? 0}/${stalls250 ?? 0}`)
        if (lowRatio != null && lowRatio < 0.55 && low1Fps != null) reasons.push(`1% low=${low1Fps.toFixed(1)} FPS`)
        pacingRecommendations.push(`Unstable frame pacing (${reasons.join(', ')}): keep Smooth frame pacing enabled, test a steady FPS cap matching your sustained native rate, and complete shader preparation before re-measuring.`)
      }

      if (presentMs != null && presentMs >= 10) {
        pacingRecommendations.push(`Elevated presentation wait (${presentMs.toFixed(2)} ms): inspect VSync, Frame Generation queueing, and active FPS limiters.`)
      }
      if (gpuWaitMs != null && gpuWaitMs >= 15) {
        measuredFindings.push(`Measured GPU fence wait averaged ${gpuWaitMs.toFixed(2)} ms/frame.`)
      }
      if (tel.dominantSpikeCause && !['none', 'unknown'].includes(tel.dominantSpikeCause.toLowerCase())) {
        const sc = tel.dominantSpikeCause.toLowerCase()
        if (sc === 'present') {
          pacingRecommendations.push('Presentation bottleneck (dominant spike cause: present): prioritize VSync, Frame Generation queueing, and active FPS limiters rather than lowering textures or draw distance.')
        } else if (sc === 'residency' || sc === 'pso_wait') {
          pacingRecommendations.push(`Streaming/pipeline bottleneck (dominant spike cause: ${tel.dominantSpikeCause}): finish shader preparation and inspect storage queue/residency before changing visual quality.`)
        }
      }
      if (tel.bottleneck && !['Unavailable', 'Balanced'].includes(tel.bottleneck)) {
        measuredFindings.push(`Latest window bottleneck classification: ${tel.bottleneck}.`)
      }
      const queueWaiting = cleanFinite(tel.storageQueueWaiting, 0)
      const hasStreamingPressure = (lateRes ?? 0) > 0 || (missingRes ?? 0) > 0 || (churnRes ?? 0) > 0 || (queueWaiting ?? 0) > 0
      const vramNearBudget = dxgiUsedMb != null && dxgiBudgetMb != null && dxgiUsedMb >= dxgiBudgetMb * 0.9
      const sharedHighRatio = sharedGpuMemMb != null && sharedGpuBudgetMb != null && sharedGpuMemMb > sharedGpuBudgetMb * 0.75
      const confirmedSpill = (sharedGpuMemMb != null && sharedGpuMemMb > 0 && (vramNearBudget || sharedHighRatio))
      const confirmedHostPressure = (ramFreeMinMb != null && ramFreeMinMb <= 1024)
        || (processCommitMb != null && commitFreeMinMb != null && commitFreeMinMb <= 2048)

      if (vramNearBudget && dxgiUsedMb != null && dxgiBudgetMb != null) {
        if (confirmedSpill || confirmedHostPressure || hasStreamingPressure) {
          pacingRecommendations.push(`Memory pressure (DXGI adapter VRAM): usage ${dxgiUsedMb} MiB reached >= 90% of ${dxgiBudgetMb} MiB driver budget alongside ${[confirmedSpill ? 'shared spillover' : '', hasStreamingPressure ? 'streaming/residency activity' : '', confirmedHostPressure ? 'tight RAM/commit headroom' : ''].filter(Boolean).join(', ')} — optional and reversible changes (texture detail or FG Off) may restore headroom.`)
        } else {
          measuredFindings.push(`DXGI adapter VRAM usage (${dxgiUsedMb} MiB) is near driver budget (${dxgiBudgetMb} MiB) with no confirmed spillover, RAM pressure, or streaming stalls — do not lower texture quality, draw distance, or disable Frame Generation from budget proximity alone.`)
        }
      } else if (dxgiUsedMb == null && vramPeakMb != null) {
        measuredFindings.push(`Legacy title/internal texture pool peak (${vramPeakMb} MiB${legacyPoolBudgetMb != null ? ` / ${legacyPoolBudgetMb} MiB pool budget` : ''}) is reported without DXGI adapter-wide VRAM — not treated as driver adapter pressure.`)
      }
      if (sharedGpuMemMb != null && sharedGpuMemMb > 0) {
        if (confirmedSpill) {
          measuredFindings.push(`Shared GPU memory (${sharedGpuMemMb} MiB) coincides with high memory pressure — likely VRAM spill into system RAM.`)
        } else {
          measuredFindings.push(`Observed shared GPU memory: ${sharedGpuMemMb} MiB (not proof of VRAM overflow without >=90% DXGI adapter budget use or >75% shared budget use).`)
        }
      }
      if (ramFreeMinMb != null && ramFreeMinMb <= 1024) {
        measuredFindings.push(`Measured minimum free physical RAM dropped to ${ramFreeMinMb} MiB (critical memory pressure).`)
        pacingRecommendations.push(`Memory pressure (RAM): minimum free physical RAM hit ${ramFreeMinMb} MiB — close background apps or test EXJIN_PC_HEAP_MB=32 manually (reversible).`)
      }
      if (processCommitMb != null && commitFreeMinMb != null && commitFreeMinMb <= 2048) {
        measuredFindings.push(`Measured process commit hit ${processCommitMb} MiB with only ${commitFreeMinMb} MiB commit free.`)
        pacingRecommendations.push(`Memory pressure (commit): ${commitFreeMinMb} MiB free commit headroom — reduce background commit usage before enabling Frame Generation (opt-in).`)
      }
      if (psoStalls != null && psoStalls > 0) {
        measuredFindings.push(`Measured ${psoStalls} demand pipeline stall(s) in session — complete shader preparation before benchmarking.`)
      }
      if (hasStreamingPressure) {
        measuredFindings.push(`Measured streaming/residency pressure: late=${lateRes ?? '—'}, missing=${missingRes ?? '—'}, churn=${churnRes ?? '—'}${queueWaiting != null ? `, queue=${queueWaiting}` : ''}.`)
        if (!vramNearBudget) {
          pacingRecommendations.push('Streaming pressure detected without dedicated VRAM exhaustion — check storage throughput, shader preparation, and streaming backlog before altering texture quality or draw distance.')
        }
      }
      const gpuUtil = cleanFinite(tel.gpuUtilPct, 0, 100)
      if (gpuUtil != null) {
        measuredFindings.push(`Measured GPU utilization: ${gpuUtil.toFixed(0)}%.`)
        if (gpuUtil < 70 && nativeFps != null && nativeFps < 30 && !hasStreamingPressure) {
          pacingRecommendations.push(`Low GPU utilization (${gpuUtil.toFixed(0)}%) with ${nativeFps.toFixed(1)} native FPS — likely CPU/presentation/limiter bound; lowering graphics quality will probably not improve FPS.`)
        }
      }
      if (Array.isArray(tel.appliedActions) && tel.appliedActions.length) {
        const queued = tel.appliedActions.includes('empty_heaps_queued')
        const released = tel.appliedActions.includes('scratch_arenas_released')
        if (queued && !released) {
          measuredFindings.push('Background reclamation queued idle heaps for async release (`empty_heaps_queued`); actual memory drop is not yet confirmed.')
        } else if (queued && released) {
          measuredFindings.push('Background reclamation queued idle heaps (`empty_heaps_queued`) and dropped scratch buffers immediately (`scratch_arenas_released`).')
        } else if (released) {
          measuredFindings.push('Background reclamation dropped idle scratch buffers immediately (`scratch_arenas_released`).')
        }
      }
      if (fgMeasured != null) {
        fgOverheadSource = 'measured'
        measuredFindings.push(`Measured Frame Generation memory overhead: ${fgMeasured} MiB.`)
        if (fgMeasured >= 512 || (nativeFps != null && nativeFps < 30 && fgActive)) {
          pacingRecommendations.push(`Frame Generation overhead (measured ${fgMeasured} MiB): compare against FG Off on the same scene to verify whether native pacing and VRAM headroom improve.`)
        }
      } else if (fgReserved != null && fgReserved > 0) {
        fgOverheadSource = 'reserved-estimate'
        measuredFindings.push(`Frame Generation reserved budget (policy reservation, NOT measured overhead): ${fgReserved} MiB.`)
        if (fgReserved >= 512 && (tier === '4 GB' || tier === '6 GB')) {
          pacingRecommendations.push(`Frame Generation reserved budget (${fgReserved} MiB estimate, not measured) is significant on ${tier} VRAM — keep FG Off unless measured headroom confirms stability.`)
        }
      }
    }
  }

  const pixels = parseOutputPixels(launch.resolution)
  if (pixels != null && pixels >= 3840 * 2160 && (tier === '4 GB' || tier === '6 GB' || tier === '8 GB')) {
    warnings.push('4K output increases render target and Frame Generation buffer VRAM substantially on <= 8 GB GPUs.')
  } else if (pixels != null && pixels >= 2560 * 1440 && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('1440p output tightens VRAM headroom on <= 6 GB GPUs compared with 1080p.')
  }

  if (launch.console === 'series-x' && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('Series X is currently saved with limited dedicated VRAM; switching to Series S is optional and requires your confirmation.')
  }
  if (fgActive && (tier === '4 GB' || tier === '6 GB' || tier === '8 GB')) {
    if (fgOverheadSource === 'unavailable') fgOverheadSource = 'reserved-estimate'
    warnings.push('Frame Generation adds estimated VRAM overhead (~250–650 MiB, varies by resolution/provider) and is left unchanged by this recommendation.')
  }
  if (currentValues.ray_reconstruction === 'on' && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('Ray Reconstruction increases VRAM and GPU cost on <= 6 GB cards.')
  }
  if (currentValues.raw_reflections === 'on' && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('Raw reflections with Ray Reconstruction may exceed available budget on <= 6 GB GPUs.')
  }
  if (base.evidence === 'untested-starting-point') {
    warnings.push('This recommendation is an untested starting point, not a hardware-validated guarantee.')
  }

  const reasons: Record<string, string> = {
    upscaler: 'Matches detected GPU vendor capability',
    upscaler_mode: 'Balances render resolution cost and image clarity',
    texture_detail: 'Fits streamed textures within estimated dedicated VRAM budget',
    texture_sharpness: 'Keeps default sharp upscaler mip bias when manual_mip_bias is 0',
    anisotropic_filtering: 'Preserves angled surface clarity with low cost on most 6 GB+ cards',
    draw_scale: 'Controls composite object/grass distance when LOD keys are at default',
    crowd_density: 'Reduces CPU AI and draw-call pressure',
    traffic_density: 'Reduces CPU simulation and vehicle draw-call pressure',
  }

  const changes: SettingChangePreview[] = Object.entries(base.settings)
    .map(([key, proposed]) => ({
      key,
      current: currentValues[key] ?? 'default',
      proposed,
      reason: reasons[key] ?? 'Verified preset control',
    }))
    .filter(item => item.current !== item.proposed)

  const vramBudgetSource: AdvisorEvidenceSources['vramBudget'] =
    caps.budgetSource === 'driver-reported' ? 'measured'
      : caps.budgetSource === 'estimated-reserve' ? 'estimated'
        : 'unavailable'

  return {
    tier,
    ramTier: caps.ramTier,
    budgetSource: caps.budgetSource,
    estimatedBudgetGiB: caps.estimatedUsableBudgetGiB,
    presetId: base.presetId,
    consoleHint: base.consoleHint,
    evidence: base.evidence,
    evidenceSources: {
      vramBudget: vramBudgetSource,
      telemetry: telemetrySource,
      fgOverhead: fgOverheadSource,
    },
    cpuWorkerAdvice,
    measuredFindings,
    pacingRecommendations,
    requiresConfirmation: true,
    preservesProfile: true,
    summary: base.summary,
    warnings,
    proposedSettings: base.settings,
    changes,
  }
}

export function applyConfirmedRecommendation(
  rec: AdvisorRecommendation,
  confirmed: boolean,
  apply: (settings: Values) => Promise<boolean>,
): Promise<boolean> {
  if (!confirmed) return Promise.resolve(false)
  return apply({ ...rec.proposedSettings })
}
