import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import test from 'node:test'
import { buildThemeForPreset, detectActivePreset, getPreset, PALETTE_PRESETS, resolveEffectiveTokens } from '../src/palette.ts'

const read = path => readFileSync(new URL(path, import.meta.url), 'utf8')
const css = read('../src/theme.css')
const rust = read('../../crates/larp-overlay/src/theme.rs')
const config = read('../src-tauri/src/config.rs')
const rustKeys = {
  'bg': 'bg', 'bg-elevated': 'panel', 'surface': 'surface', 'surface-hover': 'hover',
  'border': 'line', 'border-strong': 'line_strong', 'fg': 'fg', 'fg-muted': 'muted',
  'fg-subtle': 'subtle', 'accent': 'accent', 'accent-fg': 'on_accent',
  'ok': 'ok', 'warn': 'warn', 'danger': 'danger',
}
function channels(hex) {
  return hex.slice(1).match(/.{2}/g).map(pair => parseInt(pair, 16) / 255)
}
function luminance(rgb) {
  const [r, g, b] = rgb.map(c => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}
function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)]
  return (Math.max(x,y) + 0.05)/(Math.min(x,y) + 0.05)
}

test('glass colours agree in the picker, persisted config, launcher CSS and native overlay', () => {
  for (const id of ['crimson', 'pearl']) {
    const preset = getPreset(id)
    assert.equal(detectActivePreset(buildThemeForPreset(id)), id)
    assert.deepEqual(resolveEffectiveTokens(buildThemeForPreset(id)), preset.tokens)
    assert.ok(PALETTE_PRESETS.includes(preset))
    const cssBlock = css.split(`[data-theme="${id}"] {`)[1].split('}')[0]
    const rustBlock = rust.split(`const ${id.toUpperCase()}: Self = Self {`)[1].split('};')[0]
    assert.ok(rust.includes(`"${id}" => Self::${id.toUpperCase()}`))
    assert.ok(config.split('fn theme_preset_supported')[1].split('fn valid_theme_color')[0].includes(`"${id}"`))
    for (const [key, value] of Object.entries(preset.tokens)) {
      assert.ok(cssBlock.includes(`--${key}: ${value};`), id + ' CSS ' + key)
      assert.ok(rustBlock.includes(`${rustKeys[key]}: Rgb::hex(0x${value.slice(1)}),`), id + ' overlay ' + key)
    }
    assert.ok(contrast(channels(preset.tokens.accent), channels(preset.tokens['accent-fg'])) >= 4.5)
    for (const surface of ['bg','bg-elevated','surface','surface-hover']) {
      const fg = channels(preset.tokens.fg)
      const base = channels(preset.tokens[surface])
      const sheen = base.map((c,i) => 0.96*c + 0.04*fg[i])
      for (const token of ['fg','fg-muted','warn','danger']) {
        for (const colour of [base, sheen]) {
          const ratio = contrast(channels(preset.tokens[token]), colour)
          assert.ok(ratio >= 4.5, `${id} ${token}/${surface}: ${ratio.toFixed(2)}`)
        }
      }
    }
  }
})

test('new palette names and descriptions have a catalog entry in every shipped locale', async () => {
  for (const name of readdirSync(new URL('../src/locales/', import.meta.url)).filter(f => f.endsWith('.ts'))) {
    const catalog = (await import('../src/locales/' + name)).default
    for (const {name: paletteName, tagline} of ['crimson', 'pearl'].map(getPreset)) {
      assert.ok(catalog[paletteName], name + ' ' + paletteName)
      assert.ok(catalog[tagline] && catalog[tagline] !== tagline, name + ' ' + tagline)
    }
  }
})

test('launcher, startup, public art and native overlay share original EX mark colours and paths', () => {
  const assets = ['Dawn.svg','Dawn-static.svg','H5.svg','H5-static.svg','H5-mini.svg'].map(name => read('../public/brand/' + name))
  const body = assets[0].match(/<rect .*?<\/svg>/)[0]
  for (const artwork of [...assets, read('../src/shell.ts'), read('../index.html')]) {
    assert.ok(artwork.includes(body))
  }
  const widget = read('../../crates/larp-overlay/src/widgets.rs')
  for (const hex of ['101014', 'f7f7f9', 'ff6575']) {
    assert.ok(body.includes('#' + hex))
    assert.ok(widget.includes('Rgb::hex(0x' + hex + ')'))
  }
  assert.match(widget, /Closed E and X polygons/)
  assert.match(read('../../crates/larp-overlay/src/settings/draw.rs'), /widgets::logo\(/)
  assert.match(read('../../crates/larp-overlay/src/perf/draw.rs'), /widgets::logo\(/)
})
