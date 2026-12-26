import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { afterEach, describe, expect, it } from 'vitest'
import {
  DEFAULT_THEME_ACCENT,
  THEME_ACCENT_PRESETS,
  applyThemeAccent,
  clearStoredThemeAccent,
  normalizeThemeAccent,
  resolveThemeAccent,
  setStoredThemeAccent,
} from '@/utils/themeAccent'

const tokens = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), '../../styles/_tokens.scss'), 'utf8')

function lightToken(name: string) {
  const value = tokens.match(new RegExp(`--${name}:\\s*(#[0-9a-f]{6});`, 'i'))?.[1]
  if (!value) throw new Error(`Missing light color token --${name}`)
  return value
}

const rgb = (hex: string) => [1, 3, 5].map(i => Number.parseInt(hex.slice(i, i + 2), 16))

function contrast(a: number[], b: number[]) {
  const luminance = (color: number[]) => color.reduce((sum, value, i) => {
    const c = value / 255
    const linear = c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
    return sum + [0.2126, 0.7152, 0.0722][i]! * linear
  }, 0.05)
  const ratio = luminance(a) / luminance(b)
  return Math.max(ratio, 1 / ratio)
}

describe('themeAccent', () => {
  afterEach(() => {
    clearStoredThemeAccent()
    const style = document.documentElement.style
    for (const name of Array.from(style)) {
      if (name.startsWith('--theme-accent')) style.removeProperty(name)
    }
  })

  it('normalizes 3-digit hex and rejects invalid values', () => {
    expect(normalizeThemeAccent('#abc')).toBe('#aabbcc')
    expect(normalizeThemeAccent('#0A84FF')).toBe('#0a84ff')
    expect(normalizeThemeAccent('blue')).toBe(DEFAULT_THEME_ACCENT)
    expect(normalizeThemeAccent('')).toBe(DEFAULT_THEME_ACCENT)
  })

  it('prefers the stored override over the site default', () => {
    setStoredThemeAccent('#7c3aed')
    expect(resolveThemeAccent('#0a84ff')).toBe('#7c3aed')
  })

  it('writes the accent onto the document element', () => {
    applyThemeAccent('#059669')
    expect(document.documentElement.style.getPropertyValue('--theme-accent')).toBe('#059669')
  })

  it('uses the same light accent before and after initialization', () => {
    applyThemeAccent(DEFAULT_THEME_ACCENT)
    for (const name of ['theme-accent-link-light', 'theme-accent-link-light-hover']) {
      expect(document.documentElement.style.getPropertyValue(`--${name}`)).toBe(lightToken(name))
    }
  })

  it.each([...THEME_ACCENT_PRESETS.map(item => item.value), '#000000', '#ffffff'])(
    'keeps light controls and selected row text legible for %s',
    (accent) => {
      applyThemeAccent(accent)
      const primary = rgb(document.documentElement.style.getPropertyValue('--theme-accent-link-light'))
      const surface = rgb(lightToken('color-surface'))
      const tint = tokens.match(/--table-selected: color-mix\(in srgb, var\(--primary\) (\d+)%/)
      expect(tint).not.toBeNull()
      const amount = Number(tint![1]) / 100
      const selected = surface.map((c, i) => Math.round(c + (primary[i]! - c) * amount))
      expect(contrast(primary, rgb('#ffffff'))).toBeGreaterThanOrEqual(4.5)
      expect(contrast(primary, selected)).toBeGreaterThanOrEqual(4.5)
      expect(contrast(rgb(lightToken('input')), surface)).toBeGreaterThanOrEqual(3)
      expect(contrast(rgb(lightToken('color-border-strong')), selected)).toBeGreaterThanOrEqual(3)
      for (const role of ['primary', 'secondary', 'tertiary', 'quaternary', 'muted', 'success', 'warning', 'danger', 'info']) {
        expect(contrast(rgb(lightToken(`color-text-${role}`)), selected), role).toBeGreaterThanOrEqual(4.5)
      }
    },
  )
})
