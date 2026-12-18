import { describe, expect, it } from 'vitest'
import * as catalog from '../useModelWhitelist'

describe('OpenAI model catalog isolation', () => {
  it('has no retired mapping loader or preset fallback', () => {
    expect(catalog).not.toHaveProperty('fetchAntigravityDefaultMappings')
    for (const platform of ['antigravity', 'bedrock', 'grok', 'anthropic', 'gemini', 'composite', '']) {
      expect(catalog.getPresetMappingsByPlatform(platform)).toEqual([])
      expect(catalog.getModelsByPlatform(platform)).toEqual([])
    }
  })

  it('offers only OpenAI models without a platform filter', () => {
    const models = catalog.getModelsByPlatform('openai')
    expect(models).toContain('gpt-6.2-sol')
    expect(models.every(id => /^(gpt-|codex-)/.test(id))).toBe(true)
    expect(catalog.allModels).toEqual(models.map(value => ({ value, label: value })))
  })

  it('keeps form changes local to the caller', () => {
    catalog.getModelsByPlatform('openai').splice(0)
    catalog.getPresetMappingsByPlatform('openai')[0].to = 'edited'
    expect(catalog.getModelsByPlatform('openai')).toContain('gpt-6.2-sol')
    expect(catalog.getPresetMappingsByPlatform('openai')[0].to).toBe('gpt-6.2-sol')
  })

  it('preserves custom Messages aliases without adding them to recommendations', () => {
    const alias = 'claude-custom'
    const mapping = { [alias]: 'gpt-6.2-sol' }
    const { allowedModels, modelMappings } = catalog.splitModelMappingObject(mapping)
    expect(catalog.buildModelMappingObject('combined', allowedModels, modelMappings)).toEqual(mapping)
    expect(catalog.allModels.map(m => m.value)).not.toContain(alias)
  })
})
