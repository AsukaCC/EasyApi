import { readdirSync, readFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const viewsRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const fullscreenHeader = 'ops/components/OpsDashboardHeader.tsx'

function collectViews(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name)
    if (entry.isDirectory()) return entry.name === '__tests__' ? [] : collectViews(path)
    return entry.name.endsWith('.tsx') ? [path] : []
  })
}

const views = collectViews(viewsRoot).map((path) => ({
  path: relative(viewsRoot, path).replaceAll('\\', '/'),
  source: readFileSync(path, 'utf8'),
}))

describe('admin page titles', () => {
  it.each(views.filter((view) => view.path !== fullscreenHeader))(
    '$path leaves the page title to the navigation',
    ({ source }) => {
      expect(source).not.toMatch(/<h1\b/)
    },
  )

  it('keeps the operations title for fullscreen mode only', () => {
    const header = views.find((view) => view.path === fullscreenHeader)
    expect(header).toBeDefined()
    expect(header?.source).toMatch(
      /\{\$\.props\.fullscreen \? \(\s*<h1[\s\S]*?views-admin-ops-components-ops-dashboard-header__heading/,
    )
    expect(header?.source.match(/<h1\b/g)).toHaveLength(1)
  })
})
