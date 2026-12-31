// SPDX-License-Identifier: GPL-3.0-or-later
// Common launcher/runtime acknowledgment normalization. No setting is written here.
export function runtimeAckFor<T>(acks: Record<string, T> | null | undefined, key: string): T | undefined {
  const canonical = key === 'adaptive_policy' ? 'controller_mode'
    : key === 'telemetry_enabled' ? 'telemetry_active' : key
  return acks?.[canonical] ?? acks?.[key]
}

export function runtimeValuesMatch(key: string, observed: string, requested: string): boolean {
  if (observed === requested) return true
  if (requested === 'on' && (observed === '1' || observed === 'true')) return true
  if (requested === 'off' && (observed === '0' || observed === 'false')) return true
  // Only compare known numeric contracts; never reinterpret arbitrary enums.
  const number = /^-?\d+(?:\.\d+)?$/
  if (['env_time_hour', 'telemetry_window'].includes(key)
      && number.test(observed) && number.test(requested)) {
    return Number(observed) === Number(requested)
  }
  // The existing scale/density runtime contract uses fractions while the
  // launcher may persist percentages. Never apply this conversion to enums.
  if (['draw_scale', 'crowd_density', 'traffic_density'].includes(key)) {
    const fraction = (value: string): number | null => {
      if (number.test(value)) return Number(value)
      if (value.endsWith('%') && number.test(value.slice(0, -1))) return Number(value.slice(0, -1)) / 100
      return null
    }
    const a = fraction(observed)
    const b = fraction(requested)
    if (a != null && b != null && a >= 0 && b >= 0 && Math.abs(a - b) < 1e-9) return true
  }
  return false
}
