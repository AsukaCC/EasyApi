import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'

const source = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

it('keeps both model selection toolbars outside the bounded scrolling areas', () => {
  const view = source('../GroupsView.tsx')
  const panels = view.split('className="views-admin-groups-view__panel-27"').slice(1)
  expect(panels).toHaveLength(2)
  for (const [i, form] of ['create', 'edit'].entries()) {
    const [toolbar, list] = panels[i].split('className="views-admin-groups-view__panel-30"')
    expect(toolbar).toContain('admin.groups.modelsList.selectAll')
    expect(list).toContain('ui.list($.' + form + 'ModelsListState.items,')
  }
  const styles = source('../../../styles/generated/_component-aliases.scss')
  const declarations = [...styles.matchAll(/\.views-admin-groups-view__panel-30\b[^{]*\{([^}]+)\}/g)].map(match => match[1]).join('')
  expect(declarations).toContain('overflow-y:auto')
  expect(declarations).toContain('max-height:16rem')
})
