// =====================
// 模型列表（硬编码，与 new-api 一致）
// =====================

// OpenAI
const openaiModels = [
  // GPT-5.2 系列
  'gpt-5.2', 'gpt-5.2-2025-12-11', 'gpt-5.2-chat-latest',
  'gpt-5.2-pro', 'gpt-5.2-pro-2025-12-11',
  // GPT-6 系列（Astra）
  'gpt-6.3-astra', 'gpt-6.2-sol', 'gpt-6.2-astra', 'gpt-6', 'gpt-6-astra', 'gpt-6.1-sol', 'gpt-6.1-terra', 'gpt-6-sol', 'gpt-6-luna',
  // GPT-5.6 系列
  'gpt-5.6', 'gpt-5.6-sol', 'gpt-5.6-terra', 'gpt-5.6-luna',
  // GPT-5.3 / Codex 系列
  'gpt-5.3-codex-spark', 'codex-auto-review',
  'gpt-4o-audio-preview', 'gpt-4o-realtime-preview',
  // GPT Image 系列
  'gpt-image-1', 'gpt-image-1.5', 'gpt-image-2', 'gpt-image-2.5-flare', 'gpt-image-2.5-sunburst',
  'gpt-image-2.6-flare', 'gpt-image-2.6-sunburst'
]

// 预设只用于推荐。用户输入的模型别名仍由下方映射函数原样处理。
export const allModels = openaiModels.map(m => ({ value: m, label: m }))

const openaiPresetMappings = [
  { label: 'GPT-6.2 Sol', from: 'gpt-6.2-sol', to: 'gpt-6.2-sol', color: 'composables-use-model-whitelist__state-10' },
  { label: 'GPT-6.3 Astra', from: 'gpt-6.3-astra', to: 'gpt-6.3-astra', color: 'composables-use-model-whitelist__state-11' },
  { label: 'GPT-6.2 Astra', from: 'gpt-6.2-astra', to: 'gpt-6.2-astra', color: 'composables-use-model-whitelist__state-11' },
  { label: 'GPT-4o', from: 'gpt-4o', to: 'gpt-4o', color: 'composables-use-model-whitelist__state-5' },
  { label: 'GPT-4o Mini', from: 'gpt-4o-mini', to: 'gpt-4o-mini', color: 'composables-use-model-whitelist__state-3' },
  { label: 'GPT-4.1', from: 'gpt-4.1', to: 'gpt-4.1', color: 'composables-use-model-whitelist__state-2' },
  { label: 'o1', from: 'o1', to: 'o1', color: 'composables-use-model-whitelist__state-4' },
  { label: 'o3', from: 'o3', to: 'o3', color: 'composables-use-model-whitelist__state-6' },
  { label: 'GPT-5.3 Codex Spark', from: 'gpt-5.3-codex-spark', to: 'gpt-5.3-codex-spark', color: 'composables-use-model-whitelist__state-8' },
  { label: 'GPT-5.2', from: 'gpt-5.2', to: 'gpt-5.2', color: 'composables-use-model-whitelist__state-9' },
  { label: 'GPT-6', from: 'gpt-6', to: 'gpt-6', color: 'composables-use-model-whitelist__state-6' },
  { label: 'GPT-6 Astra', from: 'gpt-6-astra', to: 'gpt-6-astra', color: 'composables-use-model-whitelist__state-11' },
  { label: 'GPT-6.1 Terra', from: 'gpt-6.1-terra', to: 'gpt-6.1-terra', color: 'bg-lime-100 text-lime-700' },
  { label: 'GPT-6.1 Sol', from: 'gpt-6.1-sol', to: 'gpt-6.1-sol', color: 'composables-use-model-whitelist__state-10' },
  { label: 'GPT-6 Sol', from: 'gpt-6-sol', to: 'gpt-6-sol', color: 'composables-use-model-whitelist__state-10' },
  { label: 'GPT-6 Luna', from: 'gpt-6-luna', to: 'gpt-6-luna', color: 'composables-use-model-whitelist__state-12' },
  { label: 'GPT-5.6', from: 'gpt-5.6', to: 'gpt-5.6', color: 'composables-use-model-whitelist__state-7' },
  { label: 'GPT-5.6 Sol', from: 'gpt-5.6-sol', to: 'gpt-5.6-sol', color: 'composables-use-model-whitelist__state-10' },
  { label: 'GPT-5.6 Terra', from: 'gpt-5.6-terra', to: 'gpt-5.6-terra', color: 'composables-use-model-whitelist__state-11' },
  { label: 'GPT-5.6 Luna', from: 'gpt-5.6-luna', to: 'gpt-5.6-luna', color: 'composables-use-model-whitelist__state-12' },
]

export const commonErrorCodes = [
  { value: 401, label: 'Unauthorized' },
  { value: 403, label: 'Forbidden' },
  { value: 429, label: 'Rate Limit' },
  { value: 500, label: 'Server Error' },
  { value: 502, label: 'Bad Gateway' },
  { value: 503, label: 'Unavailable' },
  { value: 529, label: 'Overloaded' }
]

// =====================
// 辅助函数
// =====================

// 按平台获取模型
export function getModelsByPlatform(platform: string): string[] {
  return platform === 'openai' ? [...openaiModels] : []
}

export function getPresetMappingsByPlatform(platform: string) {
  return platform === 'openai' ? openaiPresetMappings.map(preset => ({ ...preset })) : []
}

// =====================
// 构建模型映射对象（用于 API）
// =====================

// isValidWildcardPattern 校验通配符格式：* 只能放在末尾
// 导出供表单组件使用实时校验
export function isValidWildcardPattern(pattern: string): boolean {
  const starIndex = pattern.indexOf('*')
  if (starIndex === -1) return true // 无通配符，有效
  // * 必须在末尾，且只能有一个
  return starIndex === pattern.length - 1 && pattern.lastIndexOf('*') === starIndex
}

export type ModelRestrictionMode = 'whitelist' | 'mapping' | 'combined'

export interface ModelMappingEntry {
  from: string
  to: string
  reasoning_effort?: string
}

export function splitModelMappingObject(
  modelMapping?: Record<string, unknown> | null,
  reasoningEfforts?: Record<string, unknown> | null
): { allowedModels: string[]; modelMappings: ModelMappingEntry[] } {
  const allowedModels: string[] = []
  const modelMappings: ModelMappingEntry[] = []

  if (!modelMapping || typeof modelMapping !== 'object') {
    return { allowedModels, modelMappings }
  }

  for (const [rawFrom, rawTo] of Object.entries(modelMapping)) {
    if (typeof rawTo !== 'string') continue
    const from = rawFrom.trim()
    const to = rawTo.trim()
    if (!from || !to) continue

    const reasoningEffort = typeof reasoningEfforts?.[from] === 'string'
      ? reasoningEfforts[from].trim().toLowerCase()
      : ''

    if (from === to && !reasoningEffort) {
      allowedModels.push(from)
    } else {
      modelMappings.push({ from, to, ...(reasoningEffort ? { reasoning_effort: reasoningEffort } : {}) })
    }
  }

  return { allowedModels, modelMappings }
}

export function buildModelReasoningEffortsObject(
  modelMappings: ModelMappingEntry[]
): Record<string, string> | null {
  const reasoningEfforts: Record<string, string> = {}
  for (const mapping of modelMappings) {
    const from = mapping.from.trim()
    const effort = mapping.reasoning_effort?.trim().toLowerCase() || ''
    if (from && effort) reasoningEfforts[from] = effort
  }
  return Object.keys(reasoningEfforts).length > 0 ? reasoningEfforts : null
}

export function buildModelMappingObject(
  mode: ModelRestrictionMode,
  allowedModels: string[],
  modelMappings: ModelMappingEntry[]
): Record<string, string> | null {
  const mapping: Record<string, string> = {}

  if (mode === 'whitelist' || mode === 'combined') {
    for (const model of allowedModels) {
      const normalizedModel = model.trim()
      if (!normalizedModel) continue
      // whitelist 模式的本意是"精确模型列表"，如果用户输入了通配符（如 claude-*），
      // 写入 model_mapping 会导致 GetMappedModel() 把真实模型映射成 "claude-*"，从而转发失败。
      // 因此这里跳过包含通配符的条目。
      if (!normalizedModel.includes('*')) {
        mapping[normalizedModel] = normalizedModel
      }
    }
  }

  if (mode === 'mapping' || mode === 'combined') {
    for (const m of modelMappings) {
      const from = m.from.trim()
      const to = m.to.trim()
      if (!from || !to) continue
      // 校验通配符格式：* 只能放在末尾
      if (!isValidWildcardPattern(from)) {
        console.warn(`[buildModelMappingObject] Invalid wildcard pattern, skipped: ${from}`)
        continue
      }
      // to 不允许包含通配符
      if (to.includes('*')) {
        console.warn(`[buildModelMappingObject] Target model cannot contain a wildcard, skipped: ${from} -> ${to}`)
        continue
      }
      mapping[from] = to
    }
  }

  return Object.keys(mapping).length > 0 ? mapping : null
}
