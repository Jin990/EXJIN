import type { BackendPresetId, PresetId, Theme, Values } from './types'

export interface ThemeTokenMeta {
  key: string
  label: string
  group: 'core' | 'detail'
}

export interface PalettePreset {
  id: PresetId
  backendPreset: BackendPresetId
  name: string
  tagline: string
  scheme: 'dark' | 'light'
  tokens: Record<string, string>
}

export const THEME_TOKENS: ThemeTokenMeta[] = [
  { key: 'bg', label: 'Base', group: 'core' },
  { key: 'surface', label: 'Surface', group: 'core' },
  { key: 'fg', label: 'Text', group: 'core' },
  { key: 'accent', label: 'Accent', group: 'core' },
  { key: 'bg-elevated', label: 'Panel', group: 'detail' },
  { key: 'surface-hover', label: 'Surface Hover', group: 'detail' },
  { key: 'border', label: 'Hairline', group: 'detail' },
  { key: 'border-strong', label: 'Strong Border', group: 'detail' },
  { key: 'fg-muted', label: 'Muted Text', group: 'detail' },
  { key: 'fg-subtle', label: 'Subtle Text', group: 'detail' },
  { key: 'accent-fg', label: 'Accent Text', group: 'detail' },
  { key: 'ok', label: 'Ready / OK', group: 'detail' },
  { key: 'warn', label: 'Caution', group: 'detail' },
  { key: 'danger', label: 'Error', group: 'detail' },
]

export const CORE_TOKEN_KEYS = ['bg', 'surface', 'fg', 'accent'] as const

export const PALETTE_PRESETS: PalettePreset[] = [
  {
    id: 'crimson',
    backendPreset: 'crimson',
    name: 'Crimson Glass',
    tagline: 'Deep burgundy glass & rose accent',
    scheme: 'dark',
    tokens: {
      bg: '#130a0e',
      'bg-elevated': '#201017',
      surface: '#2b151e',
      'surface-hover': '#3a1c28',
      border: '#492232',
      'border-strong': '#7f3652',
      fg: '#fff4f5',
      'fg-muted': '#d9b6c1',
      'fg-subtle': '#a37b88',
      accent: '#ff526d',
      'accent-fg': '#1d060c',
      ok: '#5be0b3',
      warn: '#ffca72',
      danger: '#ff7d91',
    },
  },
  {
    id: 'pearl-ruby',
    backendPreset: 'pearl-ruby',
    name: 'Pearl Ruby',
    tagline: 'Luminous blush pearl & ruby accent',
    scheme: 'light',
    tokens: {
      bg: '#f5f1f2',
      'bg-elevated': '#ffffff',
      surface: '#ffffff',
      'surface-hover': '#ebe3e6',
      border: '#e0d4d8',
      'border-strong': '#c492a5',
      fg: '#25161d',
      'fg-muted': '#5d3a46',
      'fg-subtle': '#80626d',
      accent: '#a41532',
      'accent-fg': '#fff7f9',
      ok: '#1f7a5a',
      warn: '#87540d',
      danger: '#b31d37',
    },
  },
  {
    id: 'obsidian-silver',
    backendPreset: 'obsidian-silver',
    name: 'Obsidian Silver',
    tagline: 'Smoked slate glass & ice silver',
    scheme: 'dark',
    tokens: {
      bg: '#111318',
      'bg-elevated': '#1a1d24',
      surface: '#22262d',
      'surface-hover': '#2d333d',
      border: '#353c47',
      'border-strong': '#586272',
      fg: '#f5f7fa',
      'fg-muted': '#b6c0cf',
      'fg-subtle': '#838fa1',
      accent: '#d9dfe8',
      'accent-fg': '#10141a',
      ok: '#6fd9b2',
      warn: '#f0c97e',
      danger: '#ff8e9d',
    },
  },
  {
    id: 'midnight-gold',
    backendPreset: 'midnight-gold',
    name: 'Midnight Gold',
    tagline: 'Dark bronze glass & champagne gold',
    scheme: 'dark',
    tokens: {
      bg: '#15120d',
      'bg-elevated': '#211c13',
      surface: '#2e2618',
      'surface-hover': '#3d321f',
      border: '#493b22',
      'border-strong': '#7b6335',
      fg: '#fff4dc',
      'fg-muted': '#d4c4a2',
      'fg-subtle': '#9c8c6c',
      accent: '#e9bf6c',
      'accent-fg': '#1a1306',
      ok: '#67d8a8',
      warn: '#f5c35e',
      danger: '#ff8f8f',
    },
  },
  {
    id: 'arctic-blue',
    backendPreset: 'arctic-blue',
    name: 'Arctic Blue',
    tagline: 'Midnight navy glass & ice blue',
    scheme: 'dark',
    tokens: {
      bg: '#0b1427',
      'bg-elevated': '#131f36',
      surface: '#1c2944',
      'surface-hover': '#253759',
      border: '#2b4069',
      'border-strong': '#4e70a8',
      fg: '#f0f6ff',
      'fg-muted': '#adc2de',
      'fg-subtle': '#7893b8',
      accent: '#8ebeff',
      'accent-fg': '#0a172b',
      ok: '#63ddb7',
      warn: '#f6ca7c',
      danger: '#ff96a4',
    },
  },
  {
    id: 'aurora-violet',
    backendPreset: 'aurora-violet',
    name: 'Aurora Violet',
    tagline: 'Plum glass & luminous orchid',
    scheme: 'dark',
    tokens: {
      bg: '#180f22',
      'bg-elevated': '#261731',
      surface: '#382040',
      'surface-hover': '#462850',
      border: '#52305e',
      'border-strong': '#845099',
      fg: '#fff2fd',
      'fg-muted': '#d6b6d8',
      'fg-subtle': '#a27ca6',
      accent: '#f3a8e3',
      'accent-fg': '#1d0c24',
      ok: '#6de0c2',
      warn: '#ffd080',
      danger: '#ff8ea5',
    },
  },
  {
    id: 'emerald-glass',
    backendPreset: 'emerald-glass',
    name: 'Emerald Glass',
    tagline: 'Forest teal glass & mint emerald',
    scheme: 'dark',
    tokens: {
      bg: '#071a17',
      'bg-elevated': '#0f2722',
      surface: '#16332d',
      'surface-hover': '#1f453d',
      border: '#255248',
      'border-strong': '#3c8574',
      fg: '#effff8',
      'fg-muted': '#a6d4c5',
      'fg-subtle': '#6fa393',
      accent: '#63e4b5',
      'accent-fg': '#061c15',
      ok: '#63e4b5',
      warn: '#f7cf78',
      danger: '#ff99a4',
    },
  },
  {
    id: 'sunset-copper',
    backendPreset: 'sunset-copper',
    name: 'Sunset Copper',
    tagline: 'Warm umber glass & copper glow',
    scheme: 'dark',
    tokens: {
      bg: '#1b1210',
      'bg-elevated': '#281b17',
      surface: '#36231d',
      'surface-hover': '#462e26',
      border: '#54372d',
      'border-strong': '#8c5d4c',
      fg: '#fff2e7',
      'fg-muted': '#d9baa8',
      'fg-subtle': '#a3826e',
      accent: '#ffb27e',
      'accent-fg': '#211108',
      ok: '#67d9b0',
      warn: '#ffd07a',
      danger: '#ff9090',
    },
  },
]

// Preserve saved palettes and their overrides without offering them in either picker.
const LEGACY_PRESETS: PalettePreset[] = [
  {
    id: 'ember',
    backendPreset: 'ember',
    name: 'EXJIN',
    tagline: 'Graphite and ice blue',
    scheme: 'dark',
    tokens: {
      bg: '#0d1118',
      'bg-elevated': '#151d28',
      surface: '#202b39',
      'surface-hover': '#293749',
      border: '#2c3a4a',
      'border-strong': '#465a70',
      fg: '#eef3fa',
      'fg-muted': '#b0bed0',
      'fg-subtle': '#8496ad',
      accent: '#8dc5ff',
      'accent-fg': '#101c2b',
      ok: '#74d9b5',
      warn: '#f6c77b',
      danger: '#ff909d',
    },
  },
  {
    id: 'obsidian',
    backendPreset: 'obsidian',
    name: 'Obsidian',
    tagline: 'Deep matte black',
    scheme: 'dark',
    tokens: {
      bg: '#0c0c0c',
      'bg-elevated': '#121212',
      surface: '#181818',
      'surface-hover': '#222222',
      border: '#262626',
      'border-strong': '#3e3e3e',
      fg: '#f2f2f2',
      'fg-muted': '#a3a3a3',
      'fg-subtle': '#6e6e6e',
      accent: '#f5f5f5',
      'accent-fg': '#0c0c0c',
      ok: '#7fa68a',
      warn: '#bfa06c',
      danger: '#bf7575',
    },
  },
  {
    id: 'paper',
    backendPreset: 'paper',
    name: 'Paper',
    tagline: 'Warm editorial white',
    scheme: 'light',
    tokens: {
      bg: '#f7f6f3',
      'bg-elevated': '#fdfdfc',
      surface: '#efede8',
      'surface-hover': '#e5e2db',
      border: '#dedbd4',
      'border-strong': '#b5b0a6',
      fg: '#141413',
      'fg-muted': '#52504c',
      'fg-subtle': '#827f78',
      accent: '#141413',
      'accent-fg': '#fdfdfc',
      ok: '#3f6b4b',
      warn: '#7e5b20',
      danger: '#943d3d',
    },
  },
  {
    id: 'vice',
    backendPreset: 'vice',
    name: 'Vice',
    tagline: 'Midnight plum & sunset pink',
    scheme: 'dark',
    tokens: {
      bg: '#0b0714',
      'bg-elevated': '#140d21',
      surface: '#1d132e',
      'surface-hover': '#291c40',
      border: '#32224c',
      'border-strong': '#5a3880',
      fg: '#fff6fb',
      'fg-muted': '#c4b1d8',
      'fg-subtle': '#8771a1',
      accent: '#ff4d8d',
      'accent-fg': '#160510',
      ok: '#2ee6c5',
      warn: '#ffb454',
      danger: '#ff5c6c',
    },
  },
  {
    id: 'ocean',
    backendPreset: 'ocean',
    name: 'Ocean',
    tagline: 'Deep navy & neon aqua',
    scheme: 'dark',
    tokens: {
      bg: '#06111a',
      'bg-elevated': '#0b1b29',
      surface: '#112638',
      'surface-hover': '#19354d',
      border: '#1f3f59',
      'border-strong': '#32688f',
      fg: '#eef9ff',
      'fg-muted': '#9dc3d8',
      'fg-subtle': '#6289a1',
      accent: '#18e0d0',
      'accent-fg': '#04151a',
      ok: '#3ef0a8',
      warn: '#ffc266',
      danger: '#ff667a',
    },
  },
  {
    id: 'leonida',
    backendPreset: 'leonida',
    name: 'Leonida',
    tagline: 'Tropical dusk & amber gold',
    scheme: 'dark',
    tokens: {
      bg: '#120a0d',
      'bg-elevated': '#1c1015',
      surface: '#28171e',
      'surface-hover': '#362029',
      border: '#472a36',
      'border-strong': '#754356',
      fg: '#fff5ee',
      'fg-muted': '#d1aeb9',
      'fg-subtle': '#966e7b',
      accent: '#ff9442',
      'accent-fg': '#1a0a04',
      ok: '#34e0b8',
      warn: '#ffd166',
      danger: '#ff4f79',
    },
  },
  {
    id: 'zinc',
    backendPreset: 'zinc',
    name: 'Zinc',
    tagline: 'Cool neutral dark',
    scheme: 'dark',
    tokens: {
      bg: '#18181b',
      'bg-elevated': '#1f1f23',
      surface: '#27272c',
      'surface-hover': '#313138',
      border: '#32323a',
      'border-strong': '#4d4d59',
      fg: '#f4f4f6',
      'fg-muted': '#a1a1aa',
      'fg-subtle': '#71717a',
      accent: '#f4f4f6',
      'accent-fg': '#18181b',
      ok: '#7ea68d',
      warn: '#c2a46e',
      danger: '#c67d81',
    },
  },
  {
    id: 'chalk',
    backendPreset: 'chalk',
    name: 'Chalk',
    tagline: 'Crisp studio gray',
    scheme: 'light',
    tokens: {
      bg: '#e6e6e4',
      'bg-elevated': '#f0f0ee',
      surface: '#dcdcd9',
      'surface-hover': '#d0d0cc',
      border: '#c4c4c0',
      'border-strong': '#92928d',
      fg: '#171717',
      'fg-muted': '#4a4a48',
      'fg-subtle': '#72726f',
      accent: '#1a1a1a',
      'accent-fg': '#f5f5f3',
      ok: '#386144',
      warn: '#755318',
      danger: '#8c3838',
    },
  },
  {
    id: 'ink',
    backendPreset: 'obsidian',
    name: 'Ink',
    tagline: 'Pure high-contrast B&W',
    scheme: 'dark',
    tokens: {
      bg: '#000000',
      'bg-elevated': '#080808',
      surface: '#111111',
      'surface-hover': '#1d1d1d',
      border: '#2c2c2c',
      'border-strong': '#686868',
      fg: '#ffffff',
      'fg-muted': '#c2c2c2',
      'fg-subtle': '#808080',
      accent: '#ffffff',
      'accent-fg': '#000000',
      ok: '#ffffff',
      warn: '#b8b8b8',
      danger: '#ffffff',
    },
  },
]

const ALL_PRESETS = [...PALETTE_PRESETS, ...LEGACY_PRESETS]
const HEX_RE = /^#[\da-f]{6}$/i

export function isValidHex(value: string): boolean {
  return HEX_RE.test(value.trim())
}

export function normalizeHex(value: string): string {
  return value.trim().toLowerCase()
}

export function getPreset(id: PresetId): PalettePreset {
  return ALL_PRESETS.find(preset => preset.id === id) ?? PALETTE_PRESETS[0]
}

const INK_PRESET = getPreset('ink')

function matchesPresetColors(colors: Values, preset: PalettePreset): boolean {
  return THEME_TOKENS.every(({ key }) => {
    const actual = colors[key]
    return typeof actual === 'string' && actual.toLowerCase() === preset.tokens[key].toLowerCase()
  })
}

export function detectActivePreset(theme: Theme): PresetId {
  if (theme.preset === 'obsidian' && matchesPresetColors(theme.colors, INK_PRESET)) {
    return 'ink'
  }
  const found = ALL_PRESETS.find(
    preset => preset.id !== 'ink' && preset.backendPreset === theme.preset,
  )
  return found ? found.id : 'ember'
}

export function hasCustomTokenOverrides(theme: Theme): boolean {
  const active = detectActivePreset(theme)
  if (active === 'ink') return false
  return Object.keys(theme.colors).length > 0
}

export function buildThemeForPreset(id: PresetId): Theme {
  const preset = getPreset(id)
  if (id === 'ink') {
    return {
      preset: preset.backendPreset,
      colors: { ...preset.tokens },
    }
  }
  return {
    preset: preset.backendPreset,
    colors: {},
  }
}

export function resolveEffectiveTokens(theme: Theme): Record<string, string> {
  const active = detectActivePreset(theme)
  const base = getPreset(active).tokens
  const resolved: Record<string, string> = { ...base }
  for (const { key } of THEME_TOKENS) {
    const override = theme.colors[key]
    if (override && isValidHex(override)) {
      resolved[key] = normalizeHex(override)
    }
  }
  return resolved
}

export function contrastInkForHex(hex: string): string {
  const clean = hex.replace('#', '')
  const r = Number.parseInt(clean.slice(0, 2), 16)
  const g = Number.parseInt(clean.slice(2, 4), 16)
  const b = Number.parseInt(clean.slice(4, 6), 16)
  const luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255
  return luminance > 0.54 ? '#0c0c0c' : '#ffffff'
}

export function applyThemeToDocument(theme: Theme): void {
  const root = document.documentElement
  const active = detectActivePreset(theme)
  root.dataset.theme = active
  const resolved = resolveEffectiveTokens(theme)
  for (const { key } of THEME_TOKENS) {
    const custom = theme.colors[key]
    if (custom && isValidHex(custom)) {
      root.style.setProperty('--' + key, normalizeHex(custom))
    } else if (active === 'ink') {
      root.style.setProperty('--' + key, resolved[key])
    } else {
      root.style.removeProperty('--' + key)
    }
  }
}

export function formatCssTokensSnippet(theme: Theme): string {
  const active = getPreset(detectActivePreset(theme))
  const resolved = resolveEffectiveTokens(theme)
  const lines = THEME_TOKENS.map(({ key }) => `  --${key}: ${resolved[key]};`)
  return `/* EXJIN Launcher — ${active.name} Palette */\n:root {\n  color-scheme: ${active.scheme};\n${lines.join('\n')}\n}\n`
}
