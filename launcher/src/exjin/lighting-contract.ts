// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Honest Lighting & Post-Processing contract registry and Graphics card renderer.
// Keeps lens-flare resolution shift strictly separate from flare/bloom/glare intensity,
// omits unbacked interactive controls, and never simulates intensity with gamma/brightness.

export type LightingControlStatus = 'supported-resolution-only' | 'awaiting-mk-contract'

export interface LightingContractEntry {
  id: 'glare_scatter_preset' | 'bloom_intensity' | 'glare_intensity' | 'lens_flare_intensity' | 'lens_flares_screen_res_div_exponent'
  controlName: string
  status: LightingControlStatus
  lifecycle: 'live' | 'restart' | 'unavailable'
  plannedValues: string
  runtimeKey: string | null
  note: string
}

/**
 * Verified directly against ss-kit/EXJIN-Test baseline a7d65c217ed160aeb4b1eebd44da515a46cb2a9f:
 * - No runtime consumer exists for glare/scattering preset, bloom intensity, glare intensity,
 *   or lens flare intensity in crates/larp-game/src/settings.rs or crates/larp-hle/src/settings.rs.
 * - Only `lens_flares_screen_res_div_exponent` exists (untested, When::Now, resolution shift
 *   only with dynamic floor 2..=3 keeping BrightPass <=270px at >1080p or external upscalers).
 */
export const LIGHTING_CONTRACT: readonly LightingContractEntry[] = [
  {
    id: 'glare_scatter_preset',
    controlName: 'Light glare / scattering preset',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Low / Medium / Original (default)',
    runtimeKey: null,
    note: 'Interactive control omitted until MK provides a verified runtime consumer. Original appearance is preserved.',
  },
  {
    id: 'bloom_intensity',
    controlName: 'Bloom intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Awaiting verified runtime consumer. Gamma and brightness are never substituted.',
  },
  {
    id: 'glare_intensity',
    controlName: 'Glare intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Awaiting verified runtime consumer. Gamma and brightness are never substituted.',
  },
  {
    id: 'lens_flare_intensity',
    controlName: 'Lens flare intensity',
    status: 'awaiting-mk-contract',
    lifecycle: 'unavailable',
    plannedValues: 'Original (default)',
    runtimeKey: null,
    note: 'Separate from lens-flare resolution shift below. Awaiting verified intensity consumer.',
  },
  {
    id: 'lens_flares_screen_res_div_exponent',
    controlName: 'Lens flare resolution shift',
    status: 'supported-resolution-only',
    lifecycle: 'live',
    plannedValues: '0–4 (default; dynamic floor 2–3)',
    runtimeKey: 'lens_flares_screen_res_div_exponent',
    note: 'Resolution shift only — NOT intensity. Runtime clamps BrightPass <=270px at >1080p or with external upscalers (opt-out: LARP_LENS_FLARES_ABOVE_RETAIL=1). Managed in Engine overrides to avoid duplicating settings.',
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
): string {
  const flareRes = values.lens_flares_screen_res_div_exponent
  const flareModified = flareRes != null && flareRes !== '' && flareRes !== 'default'
  const currentResText = flareModified ? flareRes : 'Original (default)'

  return `
    <section class="settings-group lighting-pp-card" id="lighting-post-processing" aria-labelledby="lighting-pp-heading">
      <div class="lighting-pp-head">
        <div>
          <h3 id="lighting-pp-heading">Lighting &amp; Post-Processing</h3>
          <p class="cc-muted">Preserves original scene lighting by default. Bloom, glare, and lens-flare intensity controls remain omitted until MK verifies runtime consumers — gamma and brightness are never substituted.</p>
        </div>
        <div class="cc-btn-row">
          <button type="button" class="btn sm ghost" id="lighting-open-overrides-btn" data-lighting-action="open-overrides">Open Engine overrides</button>
          <button type="button" class="btn sm" id="lighting-restore-btn" data-lighting-action="restore-original" ${busy || !flareModified ? 'disabled' : ''}>Restore Original</button>
        </div>
      </div>
      <div class="cc-contract-table" aria-label="Lighting and post-processing runtime contract status">
        ${LIGHTING_CONTRACT.map(entry => {
          const badge = entry.status === 'supported-resolution-only'
            ? '<span class="cc-lc advisory">Resolution only · Live</span>'
            : '<span class="cc-lc unsupported">Awaiting MK contract</span>'
          const valueMeta = entry.id === 'lens_flares_screen_res_div_exponent'
            ? ` Current: <code>${escHtml(currentResText)}</code>.`
            : ''
          return `
            <div class="cc-contract-row">
              <strong>${escHtml(entry.controlName)}</strong>
              <span>${badge}</span>
              <span>${escHtml(entry.note)}${valueMeta}</span>
            </div>`
        }).join('')}
      </div>
      <p class="cc-muted">Restore Original clears any manual <code>lens_flares_screen_res_div_exponent</code> override back to console default (applies live). Existing post-processing switches (Motion blur, Depth of field, Vignette, Heat haze) remain above under Effects without duplication.</p>
    </section>`
}
