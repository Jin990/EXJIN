// EXJIN's opt-in launch-only optimizer. Never writes the title's graphics INI,
// changes a shader, or replaces an existing quality preset.
import type { Hardware, LaunchOptions } from './types'

export type OptimizerHardware = { hardware: Hardware; ramBytes: number | null }
export type OptimizerKey = 'subrenderWorkers' | 'lazyPipelines' | 'prepareMode'
export type OptimizationChange = {
  [K in OptimizerKey]: { key: K; before: LaunchOptions[K]; after: LaunchOptions[K] }
}[OptimizerKey]

export function optimizationSupported(probe: OptimizerHardware): boolean {
  const hw = probe.hardware
  const gib = 2 ** 30
  const ram = probe.ramBytes
  // No tuning for uncertain hardware, unsupported architectures, or software
  // adapters. Dedicated VRAM only; shared system memory is not extra VRAM.
  const architectures = hw.vendorId === 0x10de ? ['turing', 'ampere', 'ada', 'blackwell']
    : hw.vendorId === 0x1002 ? ['rdna2', 'rdna3', 'rdna4']
    : hw.vendorId === 0x8086 ? ['arc'] : []
  return hw.os.startsWith('Windows') && !!hw.gpu && architectures.includes(hw.arch) &&
    Number.isSafeInteger(hw.logicalCores) && hw.logicalCores >= 4 &&
    Number.isFinite(hw.vramBytes) && (hw.vramBytes ?? 0) >= 4 * gib &&
    Number.isFinite(ram) && (ram ?? 0) >= 8 * gib
}

export function optimizationPlan(probe: OptimizerHardware, launch: LaunchOptions): OptimizationChange[] {
  if (!optimizationSupported(probe)) return []
  const hw = probe.hardware
  const ram = probe.ramBytes
  const gib = 2 ** 30

  // Supported runtime values are Auto (0) and 5..8. Leave two logical
  // threads out of the estimate. This is a starting point, not a measured
  // optimum. On low RAM or fewer than 10 threads, keep upstream Auto.
  const workers = (ram ?? 0) < 14 * gib || hw.logicalCores < 10 ? 0
    : Math.max(5, Math.min(8, Math.floor((hw.logicalCores - 2) / 2)))
  const changes: OptimizationChange[] = []
  if (launch.subrenderWorkers !== workers) {
    changes.push({ key: 'subrenderWorkers', before: launch.subrenderWorkers, after: workers })
  }
  // Prefer ahead-of-time preparation over first-visit compilation pauses,
  // when the detected system has reasonable dedicated VRAM and memory.
  // This can increase startup time. Do not modify lower-memory preparation.
  if ((ram ?? 0) >= 14 * gib && (hw.vramBytes ?? 0) >= 6 * gib) {
    if (launch.lazyPipelines) changes.push({ key: 'lazyPipelines', before: true, after: false })
    if (launch.prepareMode !== 'full') changes.push({ key: 'prepareMode', before: launch.prepareMode, after: 'full' })
  }
  return changes
}
