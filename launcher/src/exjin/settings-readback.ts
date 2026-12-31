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
  return false
}
