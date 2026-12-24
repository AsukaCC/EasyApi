import type { GroupModelSettings } from '@/types'
import { hydrateModelsListState, type ModelsListState } from '../groupsModelsList'

export interface Mapping {
  from: string
  to: string
}

export function isValidModelForwarding(rows: Mapping[]): boolean {
  const sources = new Set<string>()
  return rows.every(row => {
    const source = row.from.trim()
    const target = row.to.trim()
    if (!source || !/^[^\s*]*\*?$/.test(source) || !/^[^\s*]+$/.test(target) || sources.has(source)) return false
    sources.add(source)
    return true
  })
}

export interface ModelForm {
  mappings: Mapping[]
  catalog: ModelsListState
}

export function initialModels(group: GroupModelSettings, candidates: string[]): ModelForm {
  const mappings = Object.entries(group.model_forwarding ?? {}).map(([from, to]) => ({ from, to }))
  return { mappings, catalog: hydrateModelsListState(group.models_list_config, candidates) }
}

// Match groups::forwarded_model. Only one rewrite is applied; an upstream
// account can still resolve its own alias after group selection.
export function matchGroupModel(mappings: Mapping[], source: string): string {
  const model = source.trim()
  if (!model) return ''
  const direct = mappings.find(row => row.from.trim() === model)
  if (direct) return direct.to.trim()
  let target = model
  let longest = -1
  for (const { from, to } of mappings) {
    const name = from.trim()
    if (!name.endsWith('*')) continue
    const prefix = name.slice(0, -1)
    if (prefix.length > longest && model.startsWith(prefix)) {
      longest = prefix.length
      target = to.trim()
    }
  }
  return target
}

export function modelPatch(initial: ModelForm, form: ModelForm): GroupModelSettings {
  const patch: GroupModelSettings = {}
  if (JSON.stringify(initial.mappings) !== JSON.stringify(form.mappings)) {
    patch.model_forwarding = Object.fromEntries(form.mappings.map(m => [m.from.trim(), m.to.trim()]))
  }
  if (JSON.stringify(initial.catalog) !== JSON.stringify(form.catalog)) {
    patch.models_list_config = {
      enabled: form.catalog.enabled,
      models: form.catalog.items.filter(i => i.selected).map(i => i.id),
    }
  }
  return patch
}

export function modelError(form: ModelForm) {
  if (!isValidModelForwarding(form.mappings)) return 'mapping'
  if (form.catalog.enabled && !form.catalog.items.some(i => i.selected)) return 'empty'
  return null
}
