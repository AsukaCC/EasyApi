import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

const source = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

it('keeps both model selection toolbars outside the bounded scrolling areas', () => {
  const view = document.createElement('template')
  view.innerHTML = source('../GroupsView.tsx').split('<script')[0]
  const root = view.content.querySelector('template')!.content
  const panels = root.querySelectorAll('.views-admin-groups-view__panel-27')
  expect(panels).toHaveLength(2)
  for (const panel of panels) {
    const [toolbar, list] = panel.children
    expect(toolbar.textContent).toContain('admin.groups.modelsList.selectAll')
    expect(list.classList.contains('views-admin-groups-view__panel-30')).toBe(true)
    expect(list.querySelector('[v-for]')).not.toBeNull()
  }
  const styles = source('../../../styles/generated/_component-aliases.scss')
  const declarations = [...styles.matchAll(/\.views-admin-groups-view__panel-30\b[^{]*\{([^}]+)\}/g)].map(match => match[1]).join('')
  expect(declarations).toContain('overflow-y:auto')
  expect(declarations).toContain('max-height:16rem')
})
