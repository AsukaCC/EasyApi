import { describe, expect, it } from 'vitest'

import {
  buildModelMappingObject,
  buildModelReasoningEffortsObject,
  getModelsByPlatform,
  splitModelMappingObject
} from '../useModelWhitelist'

describe('useModelWhitelist', () => {
  it('openai 模型列表移除 GPT-5.4/5.5 全家族', () => {
    const models = getModelsByPlatform('openai')

    expect(models.some(model => /^gpt-5\.[45](?:$|[-.])/.test(model))).toBe(false)
    expect(models).toContain('codex-auto-review')
    expect(models).toContain('gpt-5.6')
    expect(models).toContain('gpt-6-sol')
    expect(models).toContain('gpt-6-luna')
    expect(models.filter(model => model.startsWith('gpt-6.3-astra'))).toEqual(['gpt-6.3-astra'])
  })

  it('openai 模型列表不再暴露已下线的 ChatGPT 登录 Codex 模型', () => {
    const models = getModelsByPlatform('openai')

    expect(models).not.toContain('gpt-5')
    expect(models).not.toContain('gpt-5.1')
    expect(models).not.toContain('gpt-5.1-codex')
    expect(models).not.toContain('gpt-5.1-codex-max')
    expect(models).not.toContain('gpt-5.1-codex-mini')
    expect(models).not.toContain('gpt-5.2-codex')
  })

  it('does not offer legacy Messages aliases as upstream models', () => {
    expect(getModelsByPlatform('claude')).toEqual([])
    expect(getModelsByPlatform('anthropic')).toEqual([])
  })

  it('does not expose a retired provider through either spelling', () => {
    expect(getModelsByPlatform('grok')).toEqual([])
    expect(getModelsByPlatform('xai')).toEqual([])
  })

  it('combined 模式支持 Grok 4.5 官方别名映射', () => {
    const mapping = buildModelMappingObject(
      'combined',
      ['grok-4.5'],
      [
        { from: 'grok-latest', to: 'grok-4.5' },
        { from: 'grok-4.5-latest', to: 'grok-4.5' },
        { from: 'grok-build-latest', to: 'grok-4.5' }
      ]
    )

    expect(mapping).toEqual({
      'grok-4.5': 'grok-4.5',
      'grok-latest': 'grok-4.5',
      'grok-4.5-latest': 'grok-4.5',
      'grok-build-latest': 'grok-4.5'
    })
  })

  it('does not fall back to a different provider for a missing or unknown platform', () => {
    for (const key of ['', 'unknown', 'composite', 'constructor']) {
      expect(getModelsByPlatform(key)).toEqual([])
    }
  })

  it('whitelist 模式会忽略通配符条目', () => {
    const mapping = buildModelMappingObject('whitelist', ['claude-*', 'claude-sonnet-4-6'], [])
    expect(mapping).toEqual({
      'claude-sonnet-4-6': 'claude-sonnet-4-6'
    })
  })

  it('whitelist 模式会保留 GPT-5.4 官方快照的精确映射', () => {
    const mapping = buildModelMappingObject('whitelist', ['gpt-5.4-2026-03-05'], [])

    expect(mapping).toEqual({
      'gpt-5.4-2026-03-05': 'gpt-5.4-2026-03-05'
    })
  })

  it('whitelist keeps GPT-5.4 mini exact mappings', () => {
    const mapping = buildModelMappingObject('whitelist', ['gpt-5.4-mini'], [])

    expect(mapping).toEqual({
      'gpt-5.4-mini': 'gpt-5.4-mini'
    })
  })

  it('combined 模式会同时保留白名单身份映射和模型映射', () => {
    const mapping = buildModelMappingObject(
      'combined',
      ['gpt-5.4', 'claude-*'],
      [
        { from: 'gpt-latest', to: 'gpt-5.4' },
        { from: 'gpt-5.4', to: 'gpt-5.4-mini' }
      ]
    )

    expect(mapping).toEqual({
      'gpt-5.4': 'gpt-5.4-mini',
      'gpt-latest': 'gpt-5.4'
    })
  })

  it('splitModelMappingObject 会把身份映射还原成白名单，其余保留为映射', () => {
    const parsed = splitModelMappingObject(
      {
        'gpt-5.4': 'gpt-5.4',
        'gpt-latest': 'gpt-5.4',
        ' ': 'gpt-empty',
        broken: 123
      },
      { 'gpt-latest': 'HIGH' }
    )

    expect(parsed).toEqual({
      allowedModels: ['gpt-5.4'],
      modelMappings: [{ from: 'gpt-latest', to: 'gpt-5.4', reasoning_effort: 'high' }]
    })
  })

  it('buildModelReasoningEffortsObject only keeps configured mapping efforts', () => {
    expect(buildModelReasoningEffortsObject([
      { from: 'gpt-latest', to: 'gpt-5.4', reasoning_effort: ' XHIGH ' },
      { from: 'gpt-empty', to: 'gpt-5.4' },
      { from: '', to: 'gpt-5.4', reasoning_effort: 'high' }
    ])).toEqual({ 'gpt-latest': 'xhigh' })
  })

  it('同名映射配置推理强度时仍按映射回显', () => {
    expect(splitModelMappingObject(
      { 'gpt-5.6': 'gpt-5.6' },
      { 'gpt-5.6': 'high' }
    )).toEqual({
      allowedModels: [],
      modelMappings: [{ from: 'gpt-5.6', to: 'gpt-5.6', reasoning_effort: 'high' }]
    })
  })
})
