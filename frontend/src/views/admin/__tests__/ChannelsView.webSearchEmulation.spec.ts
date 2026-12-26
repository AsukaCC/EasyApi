import { describe, expect, it } from 'vitest'
import { gatewayAliases, gatewayPaths } from '@/router/gateway'
import { initialModels, modelPatch } from '../gateway/models'

// The old channel form used to overwrite hidden platform settings when saving.
// Its replacement edits only group model fields. Legacy feature data stays on the server.
describe('legacy channel entry points and model settings', () => {
  it.each([
    ['/admin/channels', gatewayPaths.traffic],
    ['/admin/channels/monitor', gatewayPaths.traffic],
    ['/admin/channels/pricing', gatewayPaths.models],
  ])('routes %s directly to its active page', (legacy, destination) => {
    expect(new Map<string, string>(gatewayAliases).get(legacy)).toBe(destination)
  })

  it('does not submit legacy web search settings while editing forwarding or the catalog', () => {
    const stored = {
      model_forwarding: { source: 'target' },
      models_list_config: { enabled: true, models: ['source'] },
      features_config: { web_search_emulation: { openai: true, archived: false } },
    }
    const original = structuredClone(stored)
    const initial = initialModels(stored, ['source'])
    const payload = modelPatch(initial, {
      mappings: [{ from: 'source', to: 'changed' }],
      catalog: { ...initial.catalog, enabled: false },
    })
    expect(payload).toStrictEqual({
      model_forwarding: { source: 'changed' },
      models_list_config: { enabled: false, models: ['source'] },
    })
    expect(stored).toEqual(original)
  })
})
