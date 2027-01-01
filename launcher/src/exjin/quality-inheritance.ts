// SPDX-License-Identifier: GPL-3.0-or-later
// EXJIN: explicit reset of quality overrides, independent of the old preset signature.
import type { Values } from '../types'

export const INHERITED_QUALITY_KEYS = [
  'bvh_quality',
  'rt_directional_shadows',
  'global_illumination_quality',
  'reflection_quality',
  'mirror_quality',
  'directional_shadow_quality',
  'local_shadow_quality',
  'shadow_soft_shadows',
  'lighting_quality',
  'particle_quality',
  'subsurface_scatter_quality',
  'tessellation',
  'texture_quality',
  'volumetrics_quality',
  'water_quality',
  'alpha_transmission',
  'decal_quality',
  'deepsurface_quality',
  'fur_display_quality',
  'hair_gpu_memory_budget',
  'hair_simulation_quality',
  'texture_streaming_quality',
  'ped_max_texture_quality',
  'ped_prop_max_texture_quality',
  'pom_quality',
  'shadow_alpha_shadow_quality',
  'shadow_grass_shadows',
  'tree_quality',
  'imposter_quality',
  'vehicle_max_texture_quality',
  'volumetrics_lighting_quality',
  'water_lighting_quality',
  'water_simulation_quality',
  'water_surface_wave_sim_quality',
  'water_tessellation_quality',
  'weapon_max_texture_quality',
  'timecycle_quality',
] as const

const inheritedKeys = new Set<string>(INHERITED_QUALITY_KEYS)

export function isInheritedQualityKey(key: string): boolean {
  return inheritedKeys.has(key)
}

/** Reset only recognized, advertised quality overrides. Preserve pinned and curated values. */
export function qualityResetChanges(values: Values, definitions: Iterable<string>,
  pins: object = {}, curated: Values = {}): Values {
  const advertised = new Set(definitions)
  const changes: Values = {}
  for (const key of INHERITED_QUALITY_KEYS) {
    const value = values[key]
    if (advertised.has(key) && !Object.hasOwn(pins, key) && value && value !== 'default' && value !== curated[key]) {
      changes[key] = 'default'
    }
  }
  return changes
}

export function inheritedQualityNote(key: string, saved: string): string | undefined {
  return isInheritedQualityKey(key) && saved === 'default'
    ? 'Default removes the override; the active console profile may choose Low, Medium or another value.'
    : undefined
}
