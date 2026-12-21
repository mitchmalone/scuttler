/**
 * The generated tokens must reproduce the hand-written `BUILTIN_THEMES` the tui
 * shipped before generation existed (packages/tui/src/themes.ts as of 2026-09-11),
 * exactly. The fixture is that object, copied verbatim.
 */
import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

import { isLight, parseHex } from './color.ts'
import { buildTokens, orderThemes } from './generate.ts'
import { parseThemeFile, resolve } from './palette.ts'
import { renderTheme } from './render.ts'
import { type ThemeTokens, toTokens } from './tokens.ts'

const THEMES_DIR = fileURLToPath(new URL('../themes', import.meta.url))

const CURRENT_TUI_THEMES: Record<string, ThemeTokens> = {
  scuttler: {
    bg: '#1c1d2a',
    surface: '#262838',
    glass: 'rgba(28, 29, 42, 0.96)',
    border: '#393b54',
    fg: '#b5b9d9',
    dim: '#73747c',
    accent: '#ff6b8c',
    sigil: '#ff6b8c',
    bang: '#d29922',
    selected: 'rgba(181, 185, 217, 0.12)',
    warn: '#d29922',
    danger: '#f85149',
    good: '#3fb950',
  },
  dracula: {
    bg: '#282a36',
    surface: '#313445',
    glass: 'rgba(40, 42, 54, 0.96)',
    border: '#44475a',
    fg: '#f8f8f2',
    dim: '#6272a4',
    accent: '#bd93f9',
    sigil: '#50fa7b',
    bang: '#f1fa8c',
    selected: 'rgba(68, 71, 90, 0.55)',
    warn: '#f1fa8c',
    danger: '#ff5555',
    good: '#50fa7b',
  },
  terminal: {
    bg: '#000000',
    surface: '#0a120a',
    glass: 'rgba(0, 0, 0, 0.93)',
    border: '#123f12',
    fg: '#33ff33',
    dim: '#0f7f0f',
    accent: '#33ff33',
    sigil: '#33ff33',
    bang: '#33ff33',
    selected: 'rgba(51, 255, 51, 0.12)',
    warn: '#33ff33',
    danger: '#ff3333',
    good: '#33ff33',
  },
  amber: {
    bg: '#000000',
    surface: '#140d00',
    glass: 'rgba(0, 0, 0, 0.93)',
    border: '#4a3200',
    fg: '#ffb000',
    dim: '#8a5f00',
    accent: '#ffb000',
    sigil: '#ffb000',
    bang: '#ffcf60',
    selected: 'rgba(255, 176, 0, 0.12)',
    warn: '#ffcf60',
    danger: '#ff5533',
    good: '#e0a800',
  },
  catppuccin: {
    bg: '#1e1e2e',
    surface: '#313244',
    glass: 'rgba(30, 30, 46, 0.96)',
    border: '#45475a',
    fg: '#cdd6f4',
    dim: '#6c7086',
    accent: '#cba6f7',
    sigil: '#a6e3a1',
    bang: '#f9e2af',
    selected: 'rgba(203, 166, 247, 0.14)',
    warn: '#f9e2af',
    danger: '#f38ba8',
    good: '#a6e3a1',
  },
  gruvbox: {
    bg: '#282828',
    surface: '#3c3836',
    glass: 'rgba(40, 40, 40, 0.96)',
    border: '#504945',
    fg: '#ebdbb2',
    dim: '#928374',
    accent: '#fe8019',
    sigil: '#b8bb26',
    bang: '#fabd2f',
    selected: 'rgba(254, 128, 25, 0.14)',
    warn: '#fabd2f',
    danger: '#fb4934',
    good: '#b8bb26',
  },
  monokai: {
    bg: '#272822',
    surface: '#34352d',
    glass: 'rgba(39, 40, 34, 0.96)',
    border: '#49483e',
    fg: '#f8f8f2',
    dim: '#75715e',
    accent: '#f92672',
    sigil: '#a6e22e',
    bang: '#e6db74',
    selected: 'rgba(249, 38, 114, 0.14)',
    warn: '#e6db74',
    danger: '#ff6188',
    good: '#a6e22e',
  },
  nord: {
    bg: '#2e3440',
    surface: '#3b4252',
    glass: 'rgba(46, 52, 64, 0.96)',
    border: '#4c566a',
    fg: '#eceff4',
    dim: '#7b88a1',
    accent: '#88c0d0',
    sigil: '#a3be8c',
    bang: '#ebcb8b',
    selected: 'rgba(136, 192, 208, 0.14)',
    warn: '#ebcb8b',
    danger: '#bf616a',
    good: '#a3be8c',
  },
  'one-dark': {
    bg: '#282c34',
    surface: '#2c313a',
    glass: 'rgba(40, 44, 52, 0.96)',
    border: '#3e4451',
    fg: '#abb2bf',
    dim: '#5c6370',
    accent: '#61afef',
    sigil: '#98c379',
    bang: '#e5c07b',
    selected: 'rgba(97, 175, 239, 0.14)',
    warn: '#e5c07b',
    danger: '#e06c75',
    good: '#98c379',
  },
  'rose-pine': {
    bg: '#191724',
    surface: '#26233a',
    glass: 'rgba(25, 23, 36, 0.96)',
    border: '#403d52',
    fg: '#e0def4',
    dim: '#6e6a86',
    accent: '#ebbcba',
    sigil: '#9ccfd8',
    bang: '#f6c177',
    selected: 'rgba(235, 188, 186, 0.12)',
    warn: '#f6c177',
    danger: '#eb6f92',
    good: '#31748f',
  },
  solarized: {
    bg: '#002b36',
    surface: '#073642',
    glass: 'rgba(0, 43, 54, 0.96)',
    border: '#175263',
    fg: '#93a1a1',
    dim: '#586e75',
    accent: '#268bd2',
    sigil: '#859900',
    bang: '#b58900',
    selected: 'rgba(38, 139, 210, 0.14)',
    warn: '#b58900',
    danger: '#dc322f',
    good: '#859900',
  },
  'solarized-light': {
    bg: '#fdf6e3',
    surface: '#eee8d5',
    glass: 'rgba(253, 246, 227, 0.96)',
    border: '#d3cbb7',
    fg: '#657b83',
    dim: '#93a1a1',
    accent: '#268bd2',
    sigil: '#859900',
    bang: '#b58900',
    selected: 'rgba(38, 139, 210, 0.12)',
    warn: '#b58900',
    danger: '#dc322f',
    good: '#859900',
  },
  synthwave: {
    bg: '#262335',
    surface: '#34294f',
    glass: 'rgba(38, 35, 53, 0.96)',
    border: '#495495',
    fg: '#f0eff1',
    dim: '#848bbd',
    accent: '#ff7edb',
    sigil: '#72f1b8',
    bang: '#fede5d',
    selected: 'rgba(255, 126, 219, 0.14)',
    warn: '#fede5d',
    danger: '#fe4450',
    good: '#72f1b8',
  },
  'tokyo-night': {
    bg: '#1a1b26',
    surface: '#24283b',
    glass: 'rgba(26, 27, 38, 0.96)',
    border: '#3b4261',
    fg: '#c0caf5',
    dim: '#565f89',
    accent: '#7aa2f7',
    sigil: '#9ece6a',
    bang: '#e0af68',
    selected: 'rgba(122, 162, 247, 0.14)',
    warn: '#e0af68',
    danger: '#f7768e',
    good: '#9ece6a',
  },
}

/** Added in 0.9 (DECISIONS 2026-11-23): generated from their colors.toml and
 * checked by eye in Settings; pinned here so a palette edit is deliberate. */
const ADDED_0_9: Record<string, ThemeTokens> = {
  'catppuccin-latte': {
    bg: '#eff1f5',
    surface: '#e6e9ef',
    glass: 'rgba(239, 241, 245, 0.96)',
    border: '#bcc0cc',
    fg: '#4c4f69',
    dim: '#6c6f85',
    accent: '#8839ef',
    sigil: '#40a02b',
    bang: '#df8e1d',
    selected: 'rgba(136, 57, 239, 0.10)',
    warn: '#df8e1d',
    danger: '#d20f39',
    good: '#40a02b',
  },
  everforest: {
    bg: '#2d353b',
    surface: '#343f44',
    glass: 'rgba(45, 53, 59, 0.96)',
    border: '#475258',
    fg: '#d3c6aa',
    dim: '#859289',
    accent: '#a7c080',
    sigil: '#a7c080',
    bang: '#dbbc7f',
    selected: 'rgba(211, 198, 170, 0.12)',
    warn: '#dbbc7f',
    danger: '#e67e80',
    good: '#a7c080',
  },
  'everforest-light': {
    bg: '#fdf6e3',
    surface: '#f4f0d9',
    glass: 'rgba(253, 246, 227, 0.96)',
    border: '#d8d3ba',
    fg: '#5c6a72',
    dim: '#829181',
    accent: '#8da101',
    sigil: '#8da101',
    bang: '#dfa000',
    selected: 'rgba(141, 161, 1, 0.10)',
    warn: '#dfa000',
    danger: '#f85552',
    good: '#8da101',
  },
  'flexoki-light': {
    bg: '#fffcf0',
    surface: '#f2f0e5',
    glass: 'rgba(255, 252, 240, 0.96)',
    border: '#cecdc3',
    fg: '#100f0f',
    dim: '#6f6e69',
    accent: '#bc5215',
    sigil: '#66800b',
    bang: '#ad8301',
    selected: 'rgba(188, 82, 21, 0.10)',
    warn: '#ad8301',
    danger: '#af3029',
    good: '#66800b',
  },
  'gruvbox-light': {
    bg: '#fbf1c7',
    surface: '#ebdbb2',
    glass: 'rgba(251, 241, 199, 0.96)',
    border: '#bdae93',
    fg: '#3c3836',
    dim: '#7c6f64',
    accent: '#af3a03',
    sigil: '#79740e',
    bang: '#b57614',
    selected: 'rgba(175, 58, 3, 0.10)',
    warn: '#b57614',
    danger: '#9d0006',
    good: '#79740e',
  },
  'rose-pine-dawn': {
    bg: '#faf4ed',
    surface: '#f2e9e1',
    glass: 'rgba(250, 244, 237, 0.96)',
    border: '#cecacd',
    fg: '#575279',
    dim: '#797593',
    accent: '#d7827e',
    sigil: '#286983',
    bang: '#ea9d34',
    selected: 'rgba(215, 130, 126, 0.12)',
    warn: '#ea9d34',
    danger: '#b4637a',
    good: '#286983',
  },
  'tokyo-night-day': {
    bg: '#e1e2e7',
    surface: '#d0d5e3',
    glass: 'rgba(225, 226, 231, 0.96)',
    border: '#a8aecb',
    fg: '#3760bf',
    dim: '#6172b0',
    accent: '#2e7de9',
    sigil: '#587539',
    bang: '#8c6c3e',
    selected: 'rgba(46, 125, 233, 0.12)',
    warn: '#8c6c3e',
    danger: '#f52a65',
    good: '#587539',
  },
}

/** Added in 0.9.1 (DECISIONS 2026-12-18): after Polymet's ten palette cards. Generated
 * from their colors.toml; pinned here so a palette edit is deliberate. */
const ADDED_0_9_1: Record<string, ThemeTokens> = {
  abyss: {
    bg: '#06111b',
    surface: '#0e1d2b',
    glass: 'rgba(6, 17, 27, 0.96)',
    border: '#0c3949',
    fg: '#e7f7fb',
    dim: '#829096',
    accent: '#22c7ee',
    sigil: '#ff8a78',
    bang: '#f5d76e',
    selected: 'rgba(34, 199, 238, 0.14)',
    warn: '#f5d76e',
    danger: '#ff6b66',
    good: '#5ee0a0',
  },
  bloom: {
    bg: '#fff1f6',
    surface: '#ffffff',
    glass: 'rgba(255, 241, 246, 0.96)',
    border: '#ddcdd3',
    fg: '#2b0f1e',
    dim: '#7f6973',
    accent: '#d92a75',
    sigil: '#d9650f',
    bang: '#9e7700',
    selected: 'rgba(255, 155, 66, 0.26)',
    warn: '#9e7700',
    danger: '#cc3322',
    good: '#2e7e53',
  },
  cherry: {
    bg: '#170b0f',
    surface: '#27141b',
    glass: 'rgba(23, 11, 15, 0.96)',
    border: '#4a141e',
    fg: '#fff0f3',
    dim: '#97898c',
    accent: '#ff3355',
    sigil: '#ffb3bf',
    bang: '#ffc857',
    selected: 'rgba(255, 51, 85, 0.14)',
    warn: '#ffc857',
    danger: '#ff3355',
    good: '#7bd88f',
  },
  clay: {
    bg: '#f7f1e8',
    surface: '#fffcf7',
    glass: 'rgba(247, 241, 232, 0.96)',
    border: '#d4cfc6',
    fg: '#1e1a16',
    dim: '#726d68',
    accent: '#c2410c',
    sigil: '#2f6e5e',
    bang: '#9a6b00',
    selected: 'rgba(194, 65, 12, 0.14)',
    warn: '#9a6b00',
    danger: '#b4233a',
    good: '#2f6e5e',
  },
  dusk: {
    bg: '#16112a',
    surface: '#231b3f',
    glass: 'rgba(22, 17, 42, 0.96)',
    border: '#312759',
    fg: '#f4efff',
    dim: '#908b9f',
    accent: '#9277ff',
    sigil: '#ff7eb8',
    bang: '#ffd479',
    selected: 'rgba(146, 119, 255, 0.14)',
    warn: '#ffd479',
    danger: '#ff5f6d',
    good: '#6ee7a8',
  },
  ember: {
    bg: '#140e0b',
    surface: '#221813',
    glass: 'rgba(20, 14, 11, 0.96)',
    border: '#48220e',
    fg: '#fbf1e8',
    dim: '#938b85',
    accent: '#ff6a1a',
    sigil: '#ffc46b',
    bang: '#ffc46b',
    selected: 'rgba(255, 106, 26, 0.14)',
    warn: '#ffc46b',
    danger: '#f0504a',
    good: '#9ccb5a',
  },
  fern: {
    bg: '#edf6ef',
    surface: '#fbfefb',
    glass: 'rgba(237, 246, 239, 0.96)',
    border: '#c9d4cc',
    fg: '#0d1f16',
    dim: '#64726a',
    accent: '#0b7a52',
    sigil: '#0b7a52',
    bang: '#8f7500',
    selected: 'rgba(147, 233, 192, 0.26)',
    warn: '#8f7500',
    danger: '#c0392f',
    good: '#0b7a52',
  },
  moss: {
    bg: '#0f1511',
    surface: '#1a231c',
    glass: 'rgba(15, 21, 17, 0.96)',
    border: '#304222',
    fg: '#eef4ea',
    dim: '#8a9088',
    accent: '#a3e35f',
    sigil: '#f2d366',
    bang: '#f2d366',
    selected: 'rgba(163, 227, 95, 0.14)',
    warn: '#f2d366',
    danger: '#ef6b5e',
    good: '#a3e35f',
  },
  saffron: {
    bg: '#fff8e5',
    surface: '#fffdf7',
    glass: 'rgba(255, 248, 229, 0.96)',
    border: '#dcd5c3',
    fg: '#221b0e',
    dim: '#797263',
    accent: '#2b3990',
    sigil: '#b87f00',
    bang: '#b87f00',
    selected: 'rgba(236, 164, 0, 0.26)',
    warn: '#b87f00',
    danger: '#c2372b',
    good: '#4e7d1e',
  },
  tide: {
    bg: '#eef5f7',
    surface: '#ffffff',
    glass: 'rgba(238, 245, 247, 0.96)',
    border: '#cad2d6',
    fg: '#0d1b2a',
    dim: '#66717b',
    accent: '#1f5bd8',
    sigil: '#1f7a78',
    bang: '#9a7400',
    selected: 'rgba(46, 196, 182, 0.26)',
    warn: '#9a7400',
    danger: '#c8324b',
    good: '#1d7f49',
  },
}

/** Every built-in, in generated order (house theme, originals, then a-z). */
const EXPECTED: Record<string, ThemeTokens> = Object.fromEntries(
  Object.entries({ ...CURRENT_TUI_THEMES, ...ADDED_0_9, ...ADDED_0_9_1 }).sort(
    ([a], [b]) => order(a) - order(b) || a.localeCompare(b),
  ),
)

function order(name: string): number {
  const lead = Object.keys(CURRENT_TUI_THEMES).slice(0, 4)
  const i = lead.indexOf(name)
  return i < 0 ? lead.length : i
}

function load(name: string): string {
  return readFileSync(join(THEMES_DIR, name, 'colors.toml'), 'utf8')
}

const NAMES = readdirSync(THEMES_DIR).sort()

describe('themes/*/colors.toml', () => {
  it('ships exactly the built-in set', () => {
    expect(NAMES).toEqual(Object.keys(EXPECTED).sort())
  })

  it.each(NAMES)('%s reproduces the current tui tokens exactly', (name) => {
    const { palette, launcher } = parseThemeFile(load(name))
    expect(toTokens(resolve(palette), launcher)).toEqual(EXPECTED[name])
  })

  it.each(NAMES)(
    '%s declares mode and a full base palette explicitly',
    (name) => {
      const { palette } = parseThemeFile(load(name))
      for (const key of [
        'mode',
        'accent',
        'selection',
        'muted',
        'background',
        'lighter_background',
        'foreground',
        'dark_foreground',
        'red',
        'yellow',
        'green',
        'cyan',
        'blue',
        'magenta',
      ]) {
        expect(palette[key], `${name}.${key}`).toBeTruthy()
      }
    },
  )

  it('buildTokens keeps the hand-written order: house theme, originals, then a-z', () => {
    const sources = NAMES.map((name) => ({ name, text: load(name) }))
    expect(Object.keys(buildTokens(sources))).toEqual(Object.keys(EXPECTED))
    expect(orderThemes(sources).map((s) => s.name)).toEqual(
      Object.keys(EXPECTED),
    )
  })
})

/** WCAG 2 contrast ratio of two `#rrggbb` colours. */
function contrast(a: string, b: string): number {
  const channel = (v: number) => {
    const s = v / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  }
  const lum = (hex: string) => {
    const { r, g, b: blue } = parseHex(hex)
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(blue)
  }
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x) as [number, number]
  return (hi + 0.05) / (lo + 0.05)
}

/** The card gives five colours and scuttler designs the rest, so the rest is held to a
 * floor: anything drawn as text or a glyph is legible on the theme's own background. */
describe('the 0.9.1 palettes are legible on their own background', () => {
  const HUES = ['red', 'yellow', 'orange', 'green', 'cyan', 'blue', 'magenta']
  const BRIGHTS = ['red', 'yellow', 'green', 'cyan', 'blue', 'magenta']

  it.each(Object.keys(ADDED_0_9_1))('%s', (name) => {
    const { palette, launcher } = parseThemeFile(load(name))
    const c = resolve(palette)
    const tokens = toTokens(c, launcher)
    const on = (key: string) => contrast(c[key]!, c.background!)

    expect(c.mode, 'mode agrees with the background').toBe(
      isLight(c.background!) ? 'light' : 'dark',
    )
    expect(on('foreground'), 'foreground').toBeGreaterThanOrEqual(7)
    expect(on('dark_foreground'), 'dark_foreground').toBeGreaterThanOrEqual(4.5)
    for (const key of [...HUES, 'brown', 'muted', 'accent'])
      expect(on(key), key).toBeGreaterThanOrEqual(3)
    for (const key of BRIGHTS)
      expect(on(`bright_${key}`), `bright_${key}`).toBeGreaterThanOrEqual(3)
    for (const key of [
      'accent',
      'sigil',
      'bang',
      'warn',
      'danger',
      'good',
    ] as const)
      expect(contrast(tokens[key], tokens.bg), key).toBeGreaterThanOrEqual(3)
    expect(
      contrast(c.selection_foreground!, c.selection_background!),
      'text on the selection',
    ).toBeGreaterThanOrEqual(7)
  })
})

describe('builtin.generated.ts', () => {
  it('carries every colors.toml and template verbatim', async () => {
    const { BUILTIN_THEME_SOURCES, TEMPLATES } =
      await import('./builtin.generated.ts')
    for (const name of NAMES)
      expect(BUILTIN_THEME_SOURCES[name], name).toBe(load(name))
    const tplDir = fileURLToPath(new URL('../templates', import.meta.url))
    for (const file of readdirSync(tplDir).filter((f) => f.endsWith('.tpl'))) {
      expect(TEMPLATES[file], file).toBe(
        readFileSync(join(tplDir, file), 'utf8'),
      )
    }
  })

  it.each(NAMES)(
    '%s renders every template without a stray placeholder',
    async (name) => {
      const { TEMPLATES } = await import('./builtin.generated.ts')
      const out = renderTheme({ name, text: load(name), templates: TEMPLATES })
      for (const [file, text] of Object.entries(out.files)) {
        expect(text, `${name}/${file}`).not.toContain('{{')
      }
    },
  )
})
