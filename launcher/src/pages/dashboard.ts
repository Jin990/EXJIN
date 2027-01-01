import { defaultUpscalerMode, icons, outputSize } from '../controls'
import { activeConsoleProfile, graphicsPresets, matchesPreset } from '../graphics-presets'
import { getLanguage, t } from '../i18n'
import { detectActivePreset, getPreset, hasCustomTokenOverrides, resolveEffectiveTokens } from '../palette'
import { shadersReady } from '../preparation'
import {
  compactGpuName,
  displayChoice,
  formatBytes,
  formatChoiceLabel,
  formatSliderReadout,
  el,
  replaceContent,
  isNvidiaGpu,
  selectedRuntimes,
  settingValue,
  tx,
} from '../render'
import { state } from '../state'
import { esc } from '../ui'
import { currentFit } from '../vram-fit'
import { firstRunReady } from './first-run'
import { memoryBudgetBar } from '../exjin/premium-layout'
import { consoleField } from './settings/presets'

function renderBrandWordmark(extraClass = ''): string {
  return `<span class="exjin-wordmark${extraClass ? ' ' + extraClass : ''}" dir="ltr">E<span class="brand-x">X</span>JIN</span>`
}

function vramStatusLabel(verdict: string | undefined): [string, 'ok' | 'warn' | 'bad' | 'idle'] {
  switch (verdict) {
    case 'fits': return [t('Fits'), 'ok']
    case 'tight': return [t('Tight'), 'warn']
    case 'over': return [t('Over budget'), 'bad']
    default: return [t('Pending'), 'idle']
  }
}

function ramSummary(): string {
  const ramCheck = state.setupChecks.find(check => check.id === 'ram' || /^ram\b|memory/i.test(check.title))
  if (ramCheck?.detail) return ramCheck.detail
  return t('Not reported')
}

function updateStatusCopy(): { label: string; detail: string; tone: 'ok' | 'warn' | 'idle'; actionLabel: string } {
  const version = state.boot?.appVersion ? `v${state.boot.appVersion}` : t('Version unavailable')
  if (state.updateChecking) {
    return { label: t('Checking…'), detail: `EXJIN ${version}`, tone: 'idle', actionLabel: t('Checking…') }
  }
  if (state.boot?.platform?.updateMode === 'manual') {
    return { label: t('Updates'), detail: `EXJIN ${version}`, tone: 'idle', actionLabel: t('Open releases') }
  }
  if (state.updateCheckError) {
    return { label: t('Not checked'), detail: state.updateCheckError, tone: 'warn', actionLabel: t('Check again') }
  }
  const info = state.updateInfo
  if (info?.updateAvailable) {
    return {
      label: t('Update available'),
      detail: `v${info.currentVersion} → v${info.latestVersion}`,
      tone: 'warn',
      actionLabel: t('Review update'),
    }
  }
  if (info) {
    return {
      label: t('Up to date'),
      detail: `EXJIN ${info.currentVersion ? 'v' + info.currentVersion : version}`,
      tone: 'ok',
      actionLabel: t('Check again'),
    }
  }
  return {
    label: t('Not checked'),
    detail: `EXJIN ${version}`,
    tone: 'idle',
    actionLabel: t('Check updates'),
  }
}

function renderDashboard(): string {
  const hw = state.hardware
  const gpuName = hw?.gpu ? compactGpuName(hw.gpu) : state.hardwarePending ? t('Detecting…') : t('Not detected')
  const vramTotal = hw?.vramBytes ? formatBytes(hw.vramBytes) : '—'
  const driver = hw?.driverVersion || '—'
  const cores = hw?.logicalCores ? t('{0} threads', hw.logicalCores) : '—'
  const ram = ramSummary()
  const profileId = activeConsoleProfile()
  const profileLabel = t(consoleField.choices?.find(([id]) => id === profileId)?.[1] ?? profileId)
  const resolution = formatChoiceLabel(
    outputSize(state.config.launch.console, state.config.launch.resolution, hw, state.config.launch.ultrawide),
  )

  const up = settingValue('upscaler')
  const provider = up === 'default' ? (isNvidiaGpu() ? 'dlss' : 'fsr') : up
  const upMode = displayChoice('upscaler_mode')
  const upscalerSummary = provider === 'off'
    ? 'TAAU'
    : `${formatChoiceLabel(provider)} ${formatChoiceLabel(upMode === 'default' ? defaultUpscalerMode(state.config.launch.console) : upMode)}`

  const presets = graphicsPresets()
  const currentPreset = presets.find(matchesPreset)
  const activePresetLabel = currentPreset ? t(currentPreset.label) : t('Custom')
  const percentReadout = (key: string) => {
    if (!state.settingsLoaded) return '—'
    const value = settingValue(key)
    const label = formatSliderReadout(key, value).text
    // Legacy or environment-derived fractional values (e.g. 0.6) are ratios.
    const ratio = value === 'default' ? label : value
    if (/^\d+(?:\.\d+)?$/.test(ratio) && Number(ratio) <= 1.5) return `${Math.round(Number(ratio) * 100)}%`
    return label
  }
  const drawScale = percentReadout('draw_scale')
  const crowdDensity = percentReadout('crowd_density')
  const trafficDensity = percentReadout('traffic_density')

  const fit = currentFit()
  const [fitLabel, fitTone] = vramStatusLabel(fit.budget_gb ? fit.verdict : undefined)
  const lang = getLanguage()
  const fmtGb = (v: number) => `${v.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} GB`
  const budgetGb = fit.budget_gb || 0
  const estGb = fit.estimated_gb || 0
  const { usage: vramPct, limit: budgetPct } = memoryBudgetBar(estGb, budgetGb, fit.total_vram_gb)

  const playing = !!state.process?.active && state.process.kind === 'play'
  const preparing = !!state.process?.active && state.process.kind === 'shaders'
  const ready = shadersReady()
  const runtimes = selectedRuntimes()
  const runtimesChecked = state.runtimesChecked && runtimes.recommended.length > 0
  const gameProblem = state.setupChecks.some(check => check.id === 'gamefiles' && check.status === 'bad')
  const setupReady = firstRunReady()

  const heroTone = playing ? 'active' : preparing ? 'busy' : gameProblem ? 'warn' : setupReady ? 'ok' : 'idle'
  const heroStatus = playing
    ? t('Game running')
    : preparing
      ? t('Preparing shaders')
      : gameProblem
        ? t('Attention needed')
        : setupReady
          ? t('Ready to play')
          : t('Setup needed')

  const update = updateStatusCopy()
  const activeThemeId = detectActivePreset(state.config.theme)
  const activeTheme = getPreset(activeThemeId)
  const themeCustom = hasCustomTokenOverrides(state.config.theme)
  const themeTokens = resolveEffectiveTokens(state.config.theme)

  const stats = state.shaderStats
  const cachedText = stats.cached != null ? stats.cached.toLocaleString(lang) : '—'
  const pipeText = stats.pipelines != null ? stats.pipelines.toLocaleString(lang) : '—'
  const processedText = stats.done != null && stats.total != null
    ? `${stats.done.toLocaleString(lang)} / ${stats.total.toLocaleString(lang)}`
    : stats.done != null ? stats.done.toLocaleString(lang) : '—'

  const presetPills = presets.map(item => `
    <span class="dash-preset-pill is-readonly${item === currentPreset ? ' is-active' : ''}" role="listitem"
      id="dash-preset-${esc(item.id)}" aria-current="${item === currentPreset ? 'true' : 'false'}"
      title="${tx(item.hint)}">
      ${tx(item.label)}
    </span>`).join('') + `
    <span class="dash-preset-pill is-readonly${!currentPreset && !state.hardwarePending ? ' is-active' : ''}" role="listitem"
      id="dash-preset-custom" aria-current="${!currentPreset && !state.hardwarePending ? 'true' : 'false'}">
      ${tx('Custom')}
    </span>`

  const themeSwatches = [themeTokens.bg, themeTokens.surface, themeTokens.accent, themeTokens.fg]
    .map(c => `<span class="dash-swatch-dot" style="background:${c}"></span>`).join('')

  return `
  <section class="exjin-dashboard exjin-signature-dashboard" aria-label="${tx('Play Dashboard')}">
    <div class="dash-hero glass-surface">
      <div class="dash-hero-glow" aria-hidden="true"></div>
      <div class="dash-hero-top">
        <div class="dash-hero-brand">
          <img class="dash-hero-logo" src="/brand/exjin-logo.png" width="60" height="60" alt="" draggable="false">
          <div class="dash-hero-copy">
            <div class="dash-hero-kicker">
              <span class="dash-status-pill ${heroTone}"><span class="dot" aria-hidden="true"></span>${esc(heroStatus)}</span>
              ${state.boot?.appVersion ? `<span class="dash-version-pill">v${esc(state.boot.appVersion)}</span>` : ''}
            </div>
            <h1>${renderBrandWordmark()}</h1>
            <p class="dash-hero-meta">
              <span>${esc(resolution)}</span>
              <span class="dash-sep">·</span>
              <span>${esc(upscalerSummary)}</span>
            </p>
          </div>
        </div>
        <div class="dash-hero-actions">
          <button type="button" class="btn ghost dash-secondary-cta" data-jump-settings="graphics">${icons.settings}<span>${tx('Graphics')}</span></button>
          <button type="button" class="btn ghost dash-secondary-cta" data-tab="System">${icons.shieldCheck}<span>${tx('System')}</span></button>
        </div>
      </div>

      <div class="dash-hw-strip">
        <div class="dash-hw-chip">
          <span class="dash-hw-label">${tx('GPU')}</span>
          <strong><bdi>${esc(gpuName)}</bdi></strong>
          <small>${esc(vramTotal)} VRAM · ${tx('Driver')} ${esc(driver)}</small>
        </div>
        <div class="dash-hw-chip">
          <span class="dash-hw-label">${tx('System RAM')}</span>
          <strong><bdi>${esc(ram)}</bdi></strong>
          <small>${esc(cores)} · ${esc(hw?.os || t('Not reported'))}</small>
        </div>
        <div class="dash-hw-chip">
          <span class="dash-hw-label">${tx('Console profile')}</span>
          <strong>${esc(profileLabel)}</strong>
          <small>${esc(activePresetLabel)} · ${esc(resolution)}</small>
        </div>
      </div>
    </div>

    <div class="dash-grid-main">
      <article class="dash-card glass-surface">
        <div class="dash-card-head">
          <div>
            <h2>${tx('VRAM & Memory Budget')}</h2>
            <p>${tx('Usable adapter budget vs estimated requirement')}</p>
          </div>
          <span class="dash-badge ${fitTone}">${esc(fitLabel)}</span>
        </div>
        <div class="dash-vram-figures">
          <div>
            <span class="dash-metric-big">${budgetGb ? esc(fmtGb(estGb)) : '—'}</span>
            <span class="dash-metric-unit">${tx('estimated')}</span>
          </div>
          <div class="dash-vram-right">
            <strong>${budgetGb ? esc(fmtGb(budgetGb)) : '—'}</strong>
            <span>${tx('usable budget')}</span>
          </div>
        </div>
        <div class="dash-vram-track" role="img" aria-label="${tx('VRAM usage estimate')}">
          <div class="dash-vram-fill ${fitTone}" style="width:${vramPct}%"></div>
          ${budgetPct > 0 ? `<span class="dash-budget-marker" style="left:${budgetPct}%" title="${tx('Usable VRAM budget')}"></span>` : ''}
        </div>
        <div class="dash-card-foot">
          <span>${hw?.vramBytes ? tx('Total VRAM: {0}', esc(vramTotal)) : tx('Waiting for GPU detection')}</span>
          <button type="button" class="link-btn" data-jump-settings="advanced">${tx('Memory settings')} →</button>
        </div>
      </article>

      <article class="dash-card glass-surface">
        <div class="dash-card-head">
          <div>
            <h2>${tx('Graphics Profile')}</h2>
            <p>${tx('Manual presets never modify your theme or display resolution')}</p>
          </div>
          <span class="dash-badge accent">${esc(activePresetLabel)}</span>
        </div>
        <div class="dash-preset-grid" role="list" aria-label="${tx('Quality preset')}">
          ${presetPills}
        </div>
        <dl class="dash-mini-facts">
          <div><dt>${tx('Upscaler')}</dt><dd>${esc(upscalerSummary)}</dd></div>
          <div><dt>${tx('Draw distance')}</dt><dd>${esc(drawScale)}</dd></div>
          <div><dt>${tx('Crowds')}</dt><dd>${esc(crowdDensity)}</dd></div>
          <div><dt>${tx('Traffic')}</dt><dd>${esc(trafficDensity)}</dd></div>
        </dl>
        <div class="dash-card-foot">
          <span>${tx('Output')}: ${esc(resolution)}</span>
          <button type="button" class="link-btn" data-jump-settings="graphics">${tx('Customize graphics')} →</button>
        </div>
      </article>
    </div>

    <div class="dash-grid-three">
      <article class="dash-card compact glass-surface">
        <div class="dash-card-head">
          <div class="dash-icon-wrap">${icons.shaders}</div>
          <span class="dash-badge ${ready ? 'ok' : preparing ? 'warn' : 'idle'}">
            ${preparing ? tx('Running') : ready ? tx('Ready') : tx('Pending')}
          </span>
        </div>
        <h3>${tx('Shader Cache')}</h3>
        <div class="dash-stat-row">
          <div><span>${tx('Processed')}</span><strong>${esc(processedText)}</strong></div>
          <div><span>${tx('Cached')}</span><strong>${esc(cachedText)}</strong></div>
          <div><span>${tx('Pipelines')}</span><strong>${esc(pipeText)}</strong></div>
        </div>
        <button type="button" id="dash-shader-action" class="btn sm ghost dash-card-btn" ${preparing || ready ? 'data-tab="Logs"' : 'data-process="shaders"'}>
          ${preparing || ready ? tx('Open logs') : tx('Prepare shaders')}
        </button>
      </article>

      <article class="dash-card compact glass-surface">
        <div class="dash-card-head">
          <div class="dash-icon-wrap">${icons.setup}</div>
          <span class="dash-badge ${!runtimesChecked ? 'idle' : runtimes.pending.length ? 'warn' : 'ok'}">
            ${!runtimesChecked ? tx('Not checked') : runtimes.pending.length ? tx('{0} pending', runtimes.pending.length) : tx('Verified')}
          </span>
        </div>
        <h3>${tx('Runtime Readiness')}</h3>
        <p class="dash-card-copy">
          ${runtimesChecked
            ? tx('{0} of {1} recommended runtimes verified.', runtimes.verified, runtimes.recommended.length)
            : tx('Check D3D12, DLSS, FSR, Streamline and SDL3 components.')}
        </p>
        <button type="button" id="dash-runtime-action" class="btn sm ghost dash-card-btn" data-tab="Runtimes">
          ${tx('Manage runtimes')}
        </button>
      </article>

      <article class="dash-card compact glass-surface">
        <div class="dash-card-head">
          <div class="dash-icon-wrap">${icons.refresh}</div>
          <span class="dash-badge ${update.tone}">${esc(update.label)}</span>
        </div>
        <h3>${tx('Updates & Build')}</h3>
        <p class="dash-card-copy">
          <bdi>${esc(update.detail)}</bdi><br>
          <span class="dash-subtle">${tx('Official source: Jin990/EXJIN')}</span>
        </p>
        <button type="button" id="dash-update-action" class="btn sm ghost dash-card-btn" ${state.boot?.platform?.updateMode === 'manual' ? 'data-action="open-link" data-link="releases"' : `data-action="${state.updateInfo?.updateAvailable && !state.updateCheckError ? 'review-update' : 'check-update'}"`}${state.updateChecking || state.updateInstalling ? ' disabled' : ''}>
          ${esc(update.actionLabel)}
        </button>
      </article>
    </div>

    <div class="dash-bottom-row">
      <div class="dash-quick-links glass-surface">
        <span class="dash-quick-label">${tx('Quick access')}</span>
        <button type="button" class="dash-chip-link" data-jump-settings="display">${icons.settings}<span>${tx('Display')}</span></button>
        <button type="button" class="dash-chip-link" data-jump-settings="advanced">${icons.spark}<span>${tx('Performance')}</span></button>
        <button type="button" class="dash-chip-link" data-jump-settings="controls">${icons.setup}<span>${tx('Controls')}</span></button>
        <button type="button" class="dash-chip-link" data-tab="Mods">${icons.mods}<span>${tx('Mods')}</span></button>
        <button type="button" class="dash-chip-link" data-tab="Saves">${icons.folder}<span>${tx('Saves')}</span></button>
        <button type="button" class="dash-chip-link" data-tab="Logs">${icons.console}<span>${tx('Logs')}</span></button>
      </div>
      <button type="button" id="dash-theme-action" class="dash-theme-card glass-surface" data-action="open-palette">
        <div class="dash-swatch-row" aria-hidden="true">${themeSwatches}</div>
        <div class="dash-theme-meta">
          <strong>${themeCustom ? tx('{0} (Custom)', t(activeTheme.name)) : tx(activeTheme.name)}</strong>
          <span>${tx('8 glass themes · Customize')}</span>
        </div>
        ${icons.palette}
      </button>
    </div>
  </section>`
}

// Re-render only when a live value actually changes, retaining stable button focus
// via the same focus-preserving helper used by the settings pages.
const dashboardMarkup = new WeakMap<HTMLElement, string>()
function updateDashboard(): void {
  const pane = el('pane')
  if (!pane?.querySelector('.exjin-dashboard')) return
  const html = renderDashboard()
  if (dashboardMarkup.get(pane) !== html) {
    replaceContent(pane, html)
    dashboardMarkup.set(pane, html)
  }
}

export { renderBrandWordmark, renderDashboard, updateDashboard }
