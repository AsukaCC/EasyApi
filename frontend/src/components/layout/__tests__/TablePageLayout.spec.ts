import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const cssPath = resolve(dirname(fileURLToPath(import.meta.url)), '../TablePageLayout.css')
const cssSource = readFileSync(cssPath, 'utf8')

describe('TablePageLayout responsive table scrolling', () => {
  it('keeps the desktop table wrapper horizontally scrollable', () => {
    const baseBlock = cssSource.match(/\.table-scroll-container[^{}]*\.table-wrapper[^{}]*\{([^{}]*)\}/)
    expect(baseBlock?.[1]).toContain('overflow-x: auto')
    expect(baseBlock?.[1]).not.toContain('scrollbar-gutter')
  })

  it('never disables horizontal scrolling at mobile widths', () => {
    const mobile = cssSource.slice(cssSource.indexOf('@media (max-width: 767px)'))
    expect(mobile).toContain('.table-wrapper')
    expect(mobile).not.toMatch(/\.table-wrapper[^{}]*\{[^}]*overflow(?:-x)?:\s*(?:visible|hidden|clip)/)
  })
})
