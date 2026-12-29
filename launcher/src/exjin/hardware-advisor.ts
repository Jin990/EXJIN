// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Pure hardware capability & VRAM budget advisor. Never auto-applies changes,
// never counts shared system RAM as dedicated VRAM, and distinguishes tested
// baselines from untested starting points.

import type { Hardware, LaunchOptions, Values } from '../types'

export type GpuVendor = 'nvidia' | 'amd' | 'intel' | 'unknown'
export type VramTierLabel = 'unknown' | '4 GB' | '6 GB' | '8 GB' | '12 GB' | '16 GB+'
export type EvidenceLevel = 'owner-control-baseline' | 'untested-starting-point' | 'unknown'

export interface HardwareCapabilities {
  vendor: GpuVendor
  arch: Hardware['arch']
  gpuName: string
  driverVersion: string
  dedicatedVramBytes: number
  dedicatedVramGiB: number
  estimatedUsableBudgetGiB: number
  reservedOsEstimateGiB: number
  logicalCores: number
  systemRamBytes: number | null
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

export function analyzeHardwareCapabilities(
  hw: Hardware | undefined,
  ramBytes: number | null = null,
): HardwareCapabilities {
  const vendor = detectGpuVendor(hw)
  const arch = hw?.arch ?? 'unknown'
  const dedicatedBytes = Math.max(0, Number.isFinite(hw?.vramBytes) ? hw!.vramBytes! : 0)
  const dedicatedGiB = dedicatedBytes / GIB
  const reserveGiB = estimateReserveGiB(dedicatedGiB)
  const usableGiB = Math.max(0, dedicatedGiB - reserveGiB)
  const nvidia = vendor === 'nvidia'
  const rtx = nvidia && ['turing', 'ampere', 'ada', 'blackwell'].includes(arch)
  const name = hw?.gpu ?? ''
  const hybridHint = /laptop|mobile|max-q/i.test(name)

  return {
    vendor,
    arch,
    gpuName: name || 'Not detected',
    driverVersion: hw?.driverVersion ?? '',
    dedicatedVramBytes: dedicatedBytes,
    dedicatedVramGiB: Number(dedicatedGiB.toFixed(2)),
    estimatedUsableBudgetGiB: Number(usableGiB.toFixed(2)),
    reservedOsEstimateGiB: Number(reserveGiB.toFixed(2)),
    logicalCores: hw?.logicalCores ?? 0,
    systemRamBytes: ramBytes != null && Number.isFinite(ramBytes) && ramBytes > 0 ? ramBytes : null,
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
  if (dedicatedVramGiB < 11.5) return '8 GB'
  if (dedicatedVramGiB < 15.5) return '12 GB'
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
    case '6 GB':
      return {
        presetId: 'rtx-6gb',
        consoleHint: 'series-s',
        evidence: caps.vendor === 'nvidia' && /3050/.test(caps.gpuName)
          ? 'owner-control-baseline'
          : 'untested-starting-point',
        summary: '6 GB VRAM starting point derived from the RTX 3050 6 GB owner control baseline. Leaves console, Frame Generation, and advanced overrides untouched.',
        settings: {
          upscaler, upscaler_mode: 'performance', texture_detail: '1 level down',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '60%', crowd_density: '25%', traffic_density: '25%',
        },
      }
    case '8 GB':
      return {
        presetId: 'balanced',
        consoleHint: 'series-s',
        evidence: 'untested-starting-point',
        summary: 'Starting point for 8 GB dedicated VRAM. Series S provides headroom; Series X or Frame Generation may tighten VRAM at higher output resolutions.',
        settings: {
          upscaler, upscaler_mode: 'quality', texture_detail: 'full',
          texture_sharpness: 'sharp', anisotropic_filtering: 'on',
          draw_scale: '100%', crowd_density: '75%', traffic_density: '75%',
        },
      }
    case '12 GB':
      return {
        presetId: 'quality',
        consoleHint: 'series-x',
        evidence: 'untested-starting-point',
        summary: 'Starting point for 12 GB dedicated VRAM. Verify memory headroom if enabling Ray Reconstruction, Frame Generation, or 4K output.',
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
        summary: 'Starting point for 16 GB+ dedicated VRAM. Higher settings remain unverified until measured on target hardware.',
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
): AdvisorRecommendation | null {
  const caps = analyzeHardwareCapabilities(hw, ramBytes)
  const tier = classifyVramTier(caps.dedicatedVramGiB)
  if (tier === 'unknown') return null

  const base = presetValuesForTier(tier, caps)
  const warnings: string[] = []
  if (caps.hybridHint) {
    warnings.push('Laptop/hybrid GPU detected: verify the dedicated GPU is active and monitor thermal/power limits.')
  }
  if (caps.systemRamBytes != null && caps.systemRamBytes < 14 * GIB) {
    warnings.push('Less than 14 GB system RAM reported: shader preparation worker count may be throttled automatically.')
  }
  if (launch.console === 'series-x' && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('Series X is currently saved with limited dedicated VRAM; switching to Series S is optional and requires your confirmation.')
  }
  if (currentValues.frame_generation && !['default', 'off'].includes(currentValues.frame_generation) && (tier === '4 GB' || tier === '6 GB')) {
    warnings.push('Frame Generation adds VRAM overhead and is left unchanged by this recommendation.')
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
