// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Honest Lighting & Post-Processing contract registry and Graphics card renderer.
// Keeps lens-flare resolution shift strictly separate from flare/bloom/glare intensity,
// omits unbacked interactive controls, and never simulates intensity with gamma/brightness.

import { getAdvancedSetting } from './advanced-settings-schema'

export const FLARE_RESOLUTION_KEY = 'lens_flares_screen_res_div_exponent'
export type LightingControlStatus = 'supported-resolution-only' | 'awaiting-mk-contract'

export interface LightingContractEntry {
  id: 'glare_scatter_preset' | 'bloom_intensity' | 'glare_intensity' | 'lens_flare_intensity' | 'volumetric_fog_intensity' | 'lens_flares_screen_res_div_exponent'
  controlName: string
  status: LightingControlStatus
  lifecycle: 'live' | 'restart' | 'unavailable'
  plannedValues: string
  runtimeKey: string | null
  note: string
}

/**
 * Verified directly against ss-kit/EXJIN-Test runtime commit c7223dd75917c8eb2145962a3db64c71e4b88dae:
 * - Optional shader-variant isolation architecture lives in crates/larp-gpu/src/exjin/lighting_variant.rs
 *   with Windows DXC + dxil.dll validation in scripts/validate-exjin-lighting-shaders.ps1.
 * - Default Original (1.0) leaves all pinned v0.7.2 cache keys byte-identical; non-default controls
 *   stay non-interactive until DXC/dxil-validated shader variants are verified.
 * - Only `lens_flares_screen_res_div_exponent` exists (untested, When::Now, resolution shift only).
 */
export const LIGHTING_CONTRACT: readonly LightingContractEntry[] = [
  {
    id: 'glare_scatter_preset',
    controlName: 'Light glare / scattering preset',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Low / Medium / Original (default)',
    runtimeKey: null,
    note: 'Awaiting DXC/dxil-validated variant via scripts/validate-exjin-lighting-shaders.ps1 (heat_haze only skips heat-haze distortion). Original appearance preserved.',
  },
  {
    id: 'bloom_intensity',
    controlName: 'Bloom intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Variant contract defined in lighting_variant.rs; omitted until Windows DXC/dxil validation passes. Gamma and brightness are never substituted.',
  },
  {
    id: 'glare_intensity',
    controlName: 'Glare intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Variant contract defined in lighting_variant.rs; omitted until Windows DXC/dxil validation passes. Gamma and brightness are never substituted.',
  },
  {
    id: 'lens_flare_intensity',
    controlName: 'Lens flare intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Separate from lens-flare resolution shift below. Omitted until Windows DXC/dxil validation passes.',
  },
  {
    id: 'volumetric_fog_intensity',
    controlName: 'Volumetric fog intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Separate from volumetrics_quality tier. Omitted until Windows DXC/dxil validation passes.',
  },
  {
    id: 'lens_flares_screen_res_div_exponent',
    controlName: 'Lens flare resolution shift',
    status: 'supported-resolution-only',
    lifecycle: 'live',
    plannedValues: '0–4 (auto floor 2–4)',
    runtimeKey: 'lens_flares_screen_res_div_exponent',
    note: 'Resolution shift only — NOT intensity. The runtime applies a size-dependent safety floor (2–4) through normal settings. This changes buffer resolution, not brightness.',
  },
]

function escHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

export function renderLightingPostProcessingCard(
  values: Readonly<Record<string, string | undefined>>,
  busy = false,
  available = true,
): string {
  const flareRes = values[FLARE_RESOLUTION_KEY] || 'default'
  const flareModified = flareRes !== 'default'
  const options = getAdvancedSetting(FLARE_RESOLUTION_KEY)?.options ?? []
  const recognized = options.some(option => option.value === flareRes)
  const disabled = busy || !available || !options.length
  const unavailable = LIGHTING_CONTRACT.filter(entry => entry.status === 'awaiting-mk-contract')
  return `
    <section class="settings-group lighting-pp-card" id="lighting-post-processing" aria-labelledby="lighting-pp-heading">
      <div class="lighting-pp-head">
        <div>
          <h3 id="lighting-pp-heading">Lighting &amp; Post-Processing</h3>
          <p class="cc-muted">Control the lens-flare buffer without changing exposure, gamma or the original scene lighting.</p>
        </div>
        <div class="cc-btn-row">
          <button type="button" class="btn sm ghost" id="lighting-open-overrides-btn" data-lighting-action="open-overrides">Engine overrides</button>
          <button type="button" class="btn sm" id="lighting-restore-btn" data-lighting-action="restore-original" ${disabled || !flareModified ? 'disabled' : ''}>Restore Original</button>
        </div>
      </div>
      <div class="exjin-flare-control">
        <div class="exjin-flare-copy">
          <label for="lighting-flare-resolution">Lens flare resolution</label>
          <p class="cc-muted" id="lighting-flare-help">Original uses the runtime safety floor (2–4). Lower-resolution buffers change flare sharpness and size; this is not bloom intensity.</p>
          <span class="exjin-flare-request">Requested: <strong>${escHtml(recognized ? (options.find(o => o.value === flareRes)?.optionName ?? flareRes) : flareRes)}</strong></span>
          <span class="exjin-flare-request">Effective: determined by runtime output size; verify in-game</span>
          ${!available ? '<p class="cc-muted">Available after the current settings are loaded and the runtime exposes this option.</p>' : ''}
        </div>
        <select id="lighting-flare-resolution" class="input exjin-flare-select" aria-describedby="lighting-flare-help" ${disabled ? 'disabled' : ''}>
          ${recognized ? '' : `<option value="" selected disabled>Unrecognized saved value</option>`}
          ${options.map(option => `<option value="${escHtml(option.value)}"${option.value === flareRes ? ' selected' : ''}>${escHtml(option.optionName)}</option>`).join('')}
        </select>
      </div>
      <details class="exjin-lighting-availability">
        <summary>Additional intensity controls (not available)</summary>
        <div class="cc-contract-table" aria-label="Unavailable lighting controls">
          ${unavailable.map(entry => `
            <div class="cc-contract-row">
              <strong>${escHtml(entry.controlName)}</strong>
              <span class="cc-lc unsupported">Unavailable</span>
              <span>Requires a verified independent runtime intensity consumer.</span>
            </div>`).join('')}
        </div>
      </details>
    </section>`
}
