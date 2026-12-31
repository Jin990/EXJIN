// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN launcher-side, explicit performance profile. This changes only
// existing advertised controls; it is not a new renderer or frame generator.
import type { Definition, LaunchOptions, Values } from '../types'

export type RealFpsTier = '936p' | '720p'
export interface RealFpsProfile {
  launch: Partial<LaunchOptions>
  settings: Values
  currentOutput: string
  proposedOutput: string
  outputPixelReductionPct: number
  pinned: string[]
  available: boolean
  blockedReason?: string
}

function dimensions(value: string): [number, number] | null {
  const match = /^(\d+)x(\d+)$/.exec(value)
  if (!match) return null
  const width = Number(match[1]), height = Number(match[2])
  return width > 0 && height > 0 && Number.isSafeInteger(width * height) ? [width, height] : null
}

function percentage(value: string | undefined): number | null {
  if (value == null || !/^\d+(?:\.\d+)?%$/.test(value)) return null
  return Number(value.slice(0, -1))
}

export function buildRealFpsProfile(input: {
  output: string
  tier: RealFpsTier
  values: Readonly<Values>
  definitions: ReadonlyMap<string, Definition>
  resolutions: readonly string[]
  supportsDlss: boolean
  supportsFsr: boolean
  supportsXess?: boolean
  pins?: Readonly<Record<string, unknown>>
}): RealFpsProfile {
  const { output, tier, values, definitions, resolutions, pins = {} } = input
  const launch: Partial<LaunchOptions> = {}, settings: Values = {}, pinned: string[] = []
  const desired = tier === '720p' ? '1280x720' : '1664x936'
  const current = dimensions(output), next = dimensions(desired)!
  let proposedOutput = output, reduction = 0
  // Never raise output cost, change aspect ratio, or request an unadvertised mode.
  if (current && current[0] * 9 === current[1] * 16
      && next[0] * next[1] < current[0] * current[1] && resolutions.includes(desired)) {
    launch.resolution = desired
    proposedOutput = desired
    reduction = 100 * (1 - (next[0] * next[1]) / (current[0] * current[1]))
  }

  function set(key: string, value: string): void {
    if (Object.hasOwn(pins, key)) { pinned.push(key); return }
    const def = definitions.get(key)
    if (!def || def.advanced || def.launchOnly || !def.choices.includes(value) || values[key] === value) return
    settings[key] = value
  }

  // Preserve a selected compatible upscaler. Only select a backend when one
  // is known to be supported and the current choice is Auto or disabled.
  const pinnedBackend = typeof pins.upscaler === 'string' ? pins.upscaler : undefined
  const backend = pinnedBackend ?? values.upscaler ?? 'default'
  if (backend === 'default' || backend === 'off') {
    if (input.supportsDlss) set('upscaler', 'dlss')
    else if (input.supportsFsr) set('upscaler', 'fsr')
  }
  // Do not replace an already lower-cost upscaling mode.
  const selectedBackend = settings.upscaler ?? backend
  const compatible = (selectedBackend === 'dlss' && input.supportsDlss)
    || (selectedBackend === 'fsr' && input.supportsFsr)
    || (selectedBackend === 'xess' && input.supportsXess)
  if (compatible
      && !['performance', 'ultra performance'].includes(values.upscaler_mode ?? 'default')) {
    set('upscaler_mode', 'performance')
  }

  // Existing launcher Off contract: removing the override means FG Off.
  // A pinned FG choice is outside this profile's authority.
  let blockedReason: string | undefined
  const fg = typeof pins.frame_generation === 'string' ? pins.frame_generation : values.frame_generation ?? 'default'
  if (!['default', 'off'].includes(fg)) {
    const def = definitions.get('frame_generation')
    if (Object.hasOwn(pins, 'frame_generation')) {
      pinned.push('frame_generation')
      blockedReason = 'Frame generation is pinned on. Turn it off before applying a real-FPS profile.'
    } else if (def && !def.advanced && !def.launchOnly) {
      if (def.choices.includes('off')) set('frame_generation', 'off')
      else settings.frame_generation = 'default'
    } else blockedReason = 'Frame generation cannot be switched off through an advertised setting.'
  }

  if (tier === '720p') {
    // Only reduce known explicit density/distance values. Never increase an
    // already sparse scene, or invent a value for an unknown default.
    for (const [key, limit] of [['crowd_density', 10], ['traffic_density', 10], ['draw_scale', 60]] as const) {
      const amount = percentage(values[key])
      if (amount != null && amount > limit) {
        if (key === 'draw_scale' && ['lod_scale', 'grass_lod', 'small_cull_threshold']
          .some(k => values[k] && values[k] !== 'default')) continue
        set(key, `${limit}%`)
      }
    }
  }

  return { launch, settings, currentOutput: output, proposedOutput, outputPixelReductionPct: reduction,
    pinned, blockedReason, available: !blockedReason && Object.keys(launch).length + Object.keys(settings).length > 0 }
}
