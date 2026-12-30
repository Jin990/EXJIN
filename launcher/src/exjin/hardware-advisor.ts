// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Pure hardware capability & VRAM budget advisor. Never auto-applies changes,
// never counts shared system RAM as dedicated VRAM, and distinguishes tested
// baselines from untested starting points.

import type { Hardware, LaunchOptions, Values } from '../types'

export type GpuVendor = 'nvidia' | 'amd' | 'intel' | 'unknown'
export type VramTierLabel = 'unknown' | '4 GB' | '6 GB' | '8 GB' | '10–12 GB' | '16 GB+'
export type RamTierLabel = 'unknown' | '< 16 GB' | '16 GB' | '32 GB+'
export type EvidenceLevel = 'owner-control-baseline' | 'untested-starting-point' | 'unknown'
export type BudgetSource = 'driver-reported' | 'estimated-reserve' | 'unavailable'

export interface AdvisorContext {
  driverBudgetBytes?: number | null
  commitPressurePct?: number | null
  hybridCpu?: boolean | null
  pCores?: number | null
  eCores?: number | null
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
  requiresConfirmation: true
  preservesProfile: true
  summary: string
  warnings: string[]
  proposedSettings: Values
  changes: SettingChangePreview[]
}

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
  const upscaler = caps.supportsDlss ? 'dlss' : 'fsr'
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

export function buildAdvisorRecommendation(
  hw: Hardware | undefined,
  currentValues: Values,
  launch: Partial<LaunchOptions>,
  ramBytes: number | null = null,
  context: AdvisorContext = {},
): AdvisorRecommendation | null {
  const caps = analyzeHardwareCapabilities(hw, ramBytes, context.driverBudgetBytes ?? null)
  const tier = classifyVramTier(caps.dedicatedVramGiB)
  if (tier === 'unknown') return null

  const base = presetValuesForTier(tier, caps)
  const warnings: string[] = []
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
  if (context.commitPressurePct != null && context.commitPressurePct >= 80) {
    warnings.push(`High system commit pressure (${context.commitPressurePct.toFixed(1)}%): reduce background memory usage before enabling Frame Generation or high texture budgets.`)
  }
  if (caps.budgetSource === 'driver-reported' && caps.estimatedUsableBudgetGiB > 0 && caps.estimatedUsableBudgetGiB < caps.dedicatedVramGiB * 0.85) {
    warnings.push(`Driver-reported GPU budget (${caps.estimatedUsableBudgetGiB.toFixed(2)} GiB) is below 85% of dedicated VRAM (${caps.dedicatedVramGiB.toFixed(2)} GiB); other apps or OS reservations are reducing headroom.`)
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
  if (currentValues.frame_generation && !['default', 'off'].includes(currentValues.frame_generation) && (tier === '4 GB' || tier === '6 GB' || tier === '8 GB')) {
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

  return {
    tier,
    ramTier: caps.ramTier,
    budgetSource: caps.budgetSource,
    estimatedBudgetGiB: caps.estimatedUsableBudgetGiB,
    presetId: base.presetId,
    consoleHint: base.consoleHint,
    evidence: base.evidence,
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
