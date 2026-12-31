// SPDX-License-Identifier: GPL-3.0-or-later
// Pure display-state helpers. Unknown counters are never interpreted as zero.
type Counter = number | null | undefined
export function streamingStatus(late: Counter, missing: Counter, pending: Counter): string {
  const pressure = (late != null && late > 0) || (missing != null && missing > 0)
  const label = pressure ? 'Active pressure' : late === 0 && missing === 0
    ? 'No reported late/missing resources' : 'Resource delivery unverified'
  return `${label} · ${pending ?? 'unknown'} pending`
}
export function frameGenerationStatus(backend: string | null | undefined, mult: Counter, xessEnabled: boolean | null | undefined): string {
  const name = backend?.trim()
  if (xessEnabled === true && (!name || ['unknown', 'off', 'none'].includes(name.toLowerCase()) || mult == null || mult < 2)) {
    return 'XeSS active · multiplier unverified'
  }
  if (!name || name.toLowerCase() === 'unknown') return 'Unknown'
  if (['off', 'none'].includes(name.toLowerCase())) return 'Off'
  return `${name}${mult != null && mult >= 2 ? ` ${mult}×` : ' · multiplier unverified'}`
}
