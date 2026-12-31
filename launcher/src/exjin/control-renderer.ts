// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.14).
// Shared schema-driven themed control primitives (segmented selectors, pill switches,
// accessible dropdowns, frame-window preset controls) and context-sensitive info panel.
// Hovering or focusing an option NEVER applies a change.

import {
  type AdvancedOptionDef,
  type AdvancedSettingDef,
  type TelemetryEffectiveHint,
  resolveEffectiveValue,
} from './advanced-settings-schema'

function escHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

export function lifecyclePillHtml(setting: AdvancedSettingDef): string {
  switch (setting.lifecycle) {
    case 'live':
      return '<span class="adv-pill live">Live</span>'
    case 'restart':
      return '<span class="adv-pill restart">Restart required</span>'
    case 'pending':
      return '<span class="adv-pill pending">Pending</span>'
    case 'unsupported':
      return '<span class="adv-pill unsupported">Unavailable</span>'
  }
}

export function renderAdvancedSettingRow(
  setting: AdvancedSettingDef,
  requested: string,
  telemetry: TelemetryEffectiveHint | null | undefined,
  disabled: boolean,
  isModified: boolean,
  prefs?: Pick<import('./advanced-settings-schema').ExjinRuntimePrefsShape, 'telemetryEnabled' | 'adaptivePolicy'>,
): string {
  const effective = resolveEffectiveValue(setting, requested, telemetry, prefs)
  const headingId = `adv-lbl-${setting.id}`
  const isUnsupported = setting.controlKind === 'status-only' || setting.storage === 'unsupported'
  let controlHtml = ''

  if (isUnsupported) {
    controlHtml = `
      <div class="adv-status-box" aria-disabled="true">
        <span class="adv-status-planned">${escHtml(setting.plannedValues ?? 'Awaiting contract')}</span>
        <span class="adv-status-blocker">${escHtml(setting.blockerNote ?? 'No verified runtime consumer yet.')}</span>
      </div>`
  } else if (setting.controlKind === 'segmented' || setting.controlKind === 'switch') {
    const cls = setting.controlKind === 'switch' ? 'adv-seg adv-switch' : 'adv-seg'
    controlHtml = `
      <div class="${cls}" role="radiogroup" aria-labelledby="${headingId}">
        ${setting.options.map(opt => {
          const active = opt.value === requested
          return `<button type="button" role="radio" class="adv-seg-btn${active ? ' is-selected' : ''}${opt.experimental ? ' is-exp' : ''}"
            aria-checked="${active}" tabindex="${active ? '0' : '-1'}"
            data-adv-setting="${escHtml(setting.id)}" data-adv-value="${escHtml(opt.value)}"
            data-adv-inspect-setting="${escHtml(setting.id)}" data-adv-inspect-option="${escHtml(opt.value)}"
            ${disabled ? 'disabled' : ''}>${escHtml(opt.optionName)}</button>`
        }).join('')}
      </div>`
  } else if (setting.controlKind === 'select') {
    controlHtml = `
      <select class="input adv-select" id="adv-input-${escHtml(setting.id)}" aria-labelledby="${headingId}"
        data-adv-select="${escHtml(setting.id)}"
        data-adv-inspect-setting="${escHtml(setting.id)}" data-adv-inspect-option="${escHtml(requested)}"
        ${disabled ? 'disabled' : ''}>
        ${setting.options.map(opt =>
          `<option value="${escHtml(opt.value)}"${opt.value === requested ? ' selected' : ''}>${escHtml(opt.optionName)}</option>`,
        ).join('')}
      </select>`
  } else if (setting.controlKind === 'window-frames' || setting.controlKind === 'decimal-hour') {
    const hour = setting.controlKind === 'decimal-hour'
    const hasPreset = setting.options.some(o => o.value === requested)
    controlHtml = `
      <div class="adv-window-wrap">
        <div class="adv-seg" role="radiogroup" aria-labelledby="${headingId}">
          ${setting.options.map(opt => {
            const active = opt.value === requested
            return `<button type="button" role="radio" class="adv-seg-btn${active ? ' is-selected' : ''}"
              aria-checked="${active}" tabindex="${active || (!hasPreset && opt.value === (hour ? '12' : '300')) ? '0' : '-1'}"
              data-adv-setting="${escHtml(setting.id)}" data-adv-value="${escHtml(opt.value)}"
              data-adv-inspect-setting="${escHtml(setting.id)}" data-adv-inspect-option="${escHtml(opt.value)}"
              ${disabled ? 'disabled' : ''}>${escHtml(opt.optionName)}</button>`
          }).join('')}
        </div>
        <div class="adv-custom-num">
          <input type="number" class="input adv-num-input" id="adv-input-${escHtml(setting.id)}"
            min="${hour ? 0 : 30}" max="${hour ? 23.999 : 3600}" step="${hour ? 0.001 : 10}" value="${escHtml(requested)}"
            aria-label="${escHtml(setting.heading)} ${hour ? 'decimal hours' : 'custom frames'}"
            data-adv-number="${escHtml(setting.id)}"
            data-adv-inspect-setting="${escHtml(setting.id)}"
            ${disabled ? 'disabled' : ''}>
          <span class="adv-unit">${hour ? 'hours' : 'frames'}</span>
        </div>
      </div>`
  }

  return `
    <article class="adv-row${isUnsupported ? ' is-unsupported' : ''}${isModified ? ' is-modified' : ''}"
      data-adv-row="${escHtml(setting.id)}"
      data-adv-inspect-setting="${escHtml(setting.id)}"
      ${isUnsupported ? 'tabindex="0"' : ''}>
      <div class="adv-row-main">
        <div class="adv-row-head">
          <span class="adv-row-title" id="${headingId}">${escHtml(setting.heading)}</span>
          ${isModified ? '<span class="adv-modified-dot" title="Modified from default">Modified</span>' : ''}
          ${lifecyclePillHtml(setting)}
        </div>
        <p class="adv-row-summary">${escHtml(setting.purpose)}</p>
        ${!isUnsupported ? `
          <div class="adv-eff-meta">
            <span>Requested: <code>${escHtml(requested)}</code></span>
            <span>Effective: <code>${escHtml(effective.text)}</code></span>
            ${effective.pendingRestart ? '<span class="adv-pill pending">Restart pending</span>' : ''}
          </div>` : ''}
      </div>
      <div class="adv-row-control">${controlHtml}</div>
    </article>`
}

export function renderContextInspector(
  setting: AdvancedSettingDef | undefined,
  optionValue: string | null,
  requested: string,
  telemetry: TelemetryEffectiveHint | null | undefined,
  prefs?: Pick<import('./advanced-settings-schema').ExjinRuntimePrefsShape, 'telemetryEnabled' | 'adaptivePolicy'>,
): string {
  if (!setting) {
    return `
      <div class="adv-inspector-card" aria-live="polite">
        <div class="adv-inspector-kicker">Context Inspector</div>
        <h4>Hover or focus any setting</h4>
        <p class="cc-muted">Select or focus a control or individual option to inspect its visual effect, measured or unknown performance impact, compatibility notes, and requested versus effective runtime state.</p>
        <p class="adv-inspector-hint">Hovering or focusing a choice never applies it.</p>
      </div>`
  }
  const activeOption: AdvancedOptionDef | undefined =
    (optionValue ? setting.options.find(o => o.value === optionValue) : undefined)
    ?? setting.options.find(o => o.value === requested)
  const effective = resolveEffectiveValue(setting, requested, telemetry, prefs)

  return `
    <div class="adv-inspector-card" aria-live="polite">
      <div class="adv-inspector-top">
        <span class="adv-inspector-kicker">Context Inspector</span>
        ${lifecyclePillHtml(setting)}
      </div>
      <h4>${escHtml(setting.heading)}</h4>
      <p class="adv-inspector-desc">${escHtml(setting.purpose)}</p>
      ${activeOption ? `
        <div class="adv-inspector-option">
          <div class="adv-inspector-opt-head">
            <strong>Option: ${escHtml(activeOption.optionName)}</strong>
            ${activeOption.value === requested ? '<span class="adv-pill live">Selected</span>' : ''}
          </div>
          <p>${escHtml(activeOption.explanation)}</p>
        </div>` : setting.plannedValues ? `
        <div class="adv-inspector-option">
          <div class="adv-inspector-opt-head"><strong>Planned values: ${escHtml(setting.plannedValues)}</strong></div>
          <p>${escHtml(setting.blockerNote ?? 'Awaiting verified runtime consumer.')}</p>
        </div>` : ''}
      <dl class="adv-inspector-dl">
        <div>
          <dt>Expected visual impact</dt>
          <dd>${escHtml(activeOption?.visualImpact ?? setting.visualImpact)}</dd>
        </div>
        <div>
          <dt>Performance / memory impact</dt>
          <dd>${escHtml(activeOption?.perfImpact ?? setting.perfImpact)}</dd>
        </div>
        <div>
          <dt>Recommended use</dt>
          <dd>${escHtml(activeOption?.recommendedFor ?? setting.recommendedUse)}</dd>
        </div>
        <div>
          <dt>Compatibility</dt>
          <dd>${escHtml(setting.compatibilityNote)}</dd>
        </div>
        <div>
          <dt>Requested vs Effective</dt>
          <dd>
            <code>${escHtml(setting.storage === 'unsupported' ? 'original (locked)' : requested)}</code>
            <span class="adv-eff-arrow">→</span>
            <code>${escHtml(effective.text)}</code>
            ${effective.pendingRestart ? ' <span class="adv-pill pending">Restart pending</span>' : ''}
          </dd>
        </div>
        ${setting.runtimeKey ? `
        <div>
          <dt>Runtime key</dt>
          <dd><code>${escHtml(setting.runtimeKey)}</code></dd>
        </div>` : ''}
      </dl>
      <p class="adv-inspector-hint">Hovering or focusing a choice never applies it.</p>
    </div>`
}

/**
 * Wires arrow-key navigation (Left/Right/Up/Down, Home/End) inside any `.adv-seg`
 * radiogroup without automatically mutating the setting value on focus move.
 */
export function wireSegmentedKeyboard(root: ParentNode): void {
  root.querySelectorAll<HTMLElement>('.adv-seg[role="radiogroup"]').forEach(group => {
    group.addEventListener('keydown', event => {
      const buttons = [...group.querySelectorAll<HTMLButtonElement>('button[role="radio"]:not(:disabled)')]
      if (!buttons.length) return
      const idx = buttons.indexOf(document.activeElement as HTMLButtonElement)
      if (idx < 0) return
      let next = -1
      if (event.key === 'ArrowRight' || event.key === 'ArrowDown') next = (idx + 1) % buttons.length
      else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') next = (idx - 1 + buttons.length) % buttons.length
      else if (event.key === 'Home') next = 0
      else if (event.key === 'End') next = buttons.length - 1
      if (next >= 0) {
        event.preventDefault()
        buttons[next].focus()
      }
    })
  })
}
