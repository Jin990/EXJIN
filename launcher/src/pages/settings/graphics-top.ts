import type { ConfigFit } from '../../budget'
import { customPreset, detectLegacyPresetOverrides, detectSettingConflicts, graphicsPresets, inheritedQualityResetChanges, matchesPreset } from '../../graphics-presets'
import { t } from '../../i18n'
import { compactGpuName, displayChoice, el, formatChoiceLabel, formatSliderReadout, isBusyProcess, replaceContent, settingValue, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'
import { renderFitHint } from '../../vram-fit'
import { settingCopy } from './copy'
import { presetControls } from './presets'

const customHint = 'Your own mix of the settings below.'

function verdict(fit: ConfigFit, preset?: string): string {
  if (!fit.budget_gb) return t('Quality preset')
  const gpu = compactGpuName(state.hardware?.gpu)
  if (fit.verdict === 'over') {
    return preset ? t('{0} needs more VRAM than your {1} has', preset, gpu) : t('Your mix needs more VRAM than your {0} has', gpu)
  }
  // Compute advice also makes the verdict tight, without any shortage of memory.
  if (fit.reasons.some(reason => !reason.params.length)) {
    return preset ? t('{0} only just fits your {1}', preset, gpu) : t('Your mix only just fits your {0}', gpu)
  }
  return preset ? t('{0} fits your {1}', preset, gpu) : t('Your mix fits your {0}', gpu)
}

function renderLegacyOverrideBanner(): string {
  if (!state.settingsLoaded || state.hardwarePending) return ''
  const report = detectLegacyPresetOverrides()
  const conflicts = detectSettingConflicts()
  const parts: string[] = []
  const inheritedCount = Object.keys(inheritedQualityResetChanges()).length
  const disabled = isBusyProcess() || state.updateInstalling || state.savingCount > 0 || !!state.editingProfile
  parts.push(`<div class="legacy-override-banner" role="note">
    <div>
      <strong>${tx('Inherited console quality')} · ${tx('{0} manual or preset overrides', inheritedCount)}</strong>
      <p>${tx('Default inherits the active console profile, not a uniform High setting. Restore clears advanced quality overrides (including manual values), preserving upscaling, frame generation, resolution, basic texture controls, and curated Pro values.')}</p>
    </div>
    <div class="legacy-actions"><button type="button" class="btn sm" data-action="reset-inherited-quality"${!inheritedCount || disabled ? ' disabled' : ''}>${tx('Restore inherited quality')}</button></div>
  </div>`)

  if (report.exactKeys.length) {
    const manualNote = report.manualKeys.length
      ? ` ${t('{0} customized override(s) will be kept.', report.manualKeys.length)}`
      : ''
    parts.push(`<div class="legacy-override-banner" id="legacy-override-banner" role="note">
      <div>
        <strong>${tx('Legacy v0.1.8 preset overrides detected ({0})', report.exactKeys.length)}</strong>
        <p>${tx('Clearing restores only legacy preset defaults and supports Undo.')}${esc(manualNote)}</p>
      </div>
      <div class="legacy-actions">
        <button type="button" class="btn sm primary" id="reset-legacy-overrides" data-action="reset-legacy-overrides">${tx('Reset legacy overrides')}</button>
      </div>
    </div>`)
  }
  const exactSet = new Set(report.exactKeys)
  const manualConflicts = conflicts
    .map(item => ({ ...item, keys: item.keys.filter(key => !exactSet.has(key)) }))
    .filter(item => item.keys.length > 0)
  if (manualConflicts.length) {
    const messages = manualConflicts.map(item =>
      item.id === 'draw-scale-pinned'
        ? t(item.message, item.keys.join(', '))
        : t(item.message, settingValue('manual_mip_bias')))
    parts.push(`<div class="legacy-override-banner" id="setting-conflict-banner" role="note">
      <div>
        <strong>${tx('Settings conflict')}</strong>
        ${messages.map(msg => `<p>${esc(msg)}</p>`).join('')}
      </div>
    </div>`)
  }
  const launchMip = state.config?.launch?.mipBias
  if (launchMip != null && Number.isFinite(launchMip) && launchMip !== 0) {
    parts.push(`<div class="legacy-override-banner" id="mip-bias-override-banner" role="note">
      <div>
        <strong>${tx('Texture LOD bias')} (${esc(String(launchMip))})</strong>
        <p>${tx('Leave blank for Default (auto). Aggressive negative values may cause flickering/artifacts and disable the packaged road correction.')}</p>
      </div>
      <div class="legacy-actions">
        <button type="button" class="btn sm primary" id="reset-mip-bias" data-revert-kind="option" data-revert-key="mipBias">${tx('Default (auto)')}</button>
      </div>
    </div>`)
  }
  return parts.join('')
}

export function renderGraphicsTop(fit: ConfigFit): string {
  const { current, group, undo } = presetControls(false)
  const label = fit.budget_gb ? `<div class="preset-label">${tx('Quality preset')}</div>` : ''
  return `<div class="verdict"><h1>${esc(verdict(fit, current && t(current.label)))}</h1>${renderFitHint(fit)}${undo}</div>
    ${label}${group}${renderLegacyOverrideBanner()}`
}

/** Describe a preset, or the player's own mix, in the side panel. */
export function showPreset(id?: string): void {
  const info = el('row-info')
  if (!info) return
  const presets = graphicsPresets()
  const preset = id === 'custom' ? undefined : presets.find(item => item.id === id) ?? presets.find(matchesPreset)
  const saved = id === 'custom' && presets.some(matchesPreset) ? customPreset() : undefined
  const value = (key: string) => preset?.settings[key] ?? saved?.settings[key] ?? settingValue(key)
  const textures = value('texture_detail')
  const facts: [string, string][] = [
    ['upscaler_mode', formatChoiceLabel(preset || saved ? value('upscaler_mode') : displayChoice('upscaler_mode'))],
    ['texture_detail', formatChoiceLabel(textures === 'default' ? 'full' : textures)],
    ...['draw_scale', 'crowd_density', 'traffic_density'].map(key => [key, formatSliderReadout(key, value(key)).text] as [string, string]),
  ]
  const extraRows = [
    ['Texture sharpness', value('texture_sharpness')],
    ['16x anisotropic', value('anisotropic_filtering')],
  ].filter(([, v]) => v && v !== 'default')
  document.querySelector('.setting-row.focused')?.classList.remove('focused')
  info.dataset.preset = preset?.id ?? 'custom'
  const hint = saved ? 'Restore custom settings' : preset?.hint ?? customHint
  info.innerHTML = `<h2>${tx(preset?.label ?? 'Custom')}</h2><p>${tx(hint)}</p>
    <dl class="costs">${facts.map(([key, text]) => `<div><dt>${tx(settingCopy[key].label)}</dt><dd>${esc(text)}</dd></div>`).join('')}${extraRows.map(([label, v]) => `<div><dt>${tx(label)}</dt><dd>${esc(formatChoiceLabel(v))}</dd></div>`).join('')}</dl>`
}

// The logo, coarser or finer like the picture each preset gives.
const letter = 'M45 37L115 37L115 54L64 54L64 71L109 71L109 88L64 88L64 105L115 105L115 122L45 122ZM128 37L152 37L171 63L190 37L214 37L184 79L214 122L190 122L171 95L152 122L128 122L158 79ZM34 145L88 145L88 198L75 215L38 215L24 201L24 184L42 184L42 193L48 198L65 198L70 192L70 162L34 162ZM100 145L144 145L144 162L131 162L131 198L144 198L144 215L100 215L100 198L113 198L113 162L100 162ZM158 145L177 145L213 185L213 145L232 145L232 215L213 215L177 175L177 215L158 215Z'

function drawArt(): void {
  const path = new Path2D(letter)
  for (const canvas of document.querySelectorAll<HTMLCanvasElement>('.look canvas')) {
    const context = canvas.getContext('2d')
    const id = canvas.dataset.art!
    const size = canvas.width
    const grid = id === 'max-fps' ? 11 : id === 'performance' ? 20 : size
    const source = document.createElement('canvas')
    source.width = source.height = grid
    const draw = source.getContext('2d', { willReadFrequently: grid < size })
    if (!context || !draw) continue
    const look = canvas.closest<HTMLElement>('.look')!
    const color = getComputedStyle(look).color
    const alpha = look.getAttribute('aria-checked') === 'true' ? 0.24 : 0.15
    draw.scale(grid / 256, grid / 256)
    draw.fillStyle = draw.strokeStyle = color
    draw.fill(path)
    if (id === 'quality') {
      draw.save()
      draw.clip(path)
      draw.globalCompositeOperation = 'destination-out'
      draw.lineWidth = 5
      draw.beginPath()
      for (let x = -40; x < 60; x++) {
        draw.moveTo(x * 15, 256)
        draw.lineTo(70 + x * 15, 0)
      }
      draw.stroke()
      draw.restore()
      draw.lineWidth = 7
      draw.stroke(path)
    }
    context.clearRect(0, 0, size, size)
    context.globalAlpha = alpha
    if (grid === size) {
      context.drawImage(source, 0, 0)
      continue
    }
    const pixels = draw.getImageData(0, 0, grid, grid).data
    const step = size / grid
    context.fillStyle = color
    for (let x = 0; x < grid; x++) {
      for (let y = 0; y < grid; y++) {
        const cover = pixels[(y * grid + x) * 4 + 3] / 255
        if (cover <= 0.12) continue
        context.globalAlpha = alpha * cover
        context.fillRect(x * step + 0.5, y * step + 0.5, step - 1.5, step - 1.5)
      }
    }
  }
}

export function drawGraphicsTop(fit: ConfigFit, show: boolean): void {
  const host = el('graphics-top')
  if (!host) return
  host.hidden = !show
  replaceContent(host, show ? renderGraphicsTop(fit) : '')
  if (show) drawArt()
}
