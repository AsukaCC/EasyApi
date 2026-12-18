import type { GroupPlatform } from '@/types'
import { buildCodexApiKeyAuthConfig } from '@/utils/codexAuthConfig'

export const OPENAI_CC_SWITCH_CODEX_MODEL = 'gpt-6.2-sol'

// Match CC Switch's Sub2API template, retaining this gateway's points unit.
// Deeplink imports accept script code, but not a usage templateType.
export const SUB2API_CC_SWITCH_USAGE_SCRIPT = String.raw`({
  request: {
    url: "{{baseUrl}}".replace(/\/+$/, "").replace(/\/v1$/, "") + "/v1/usage",
    method: "GET",
    headers: {
      "Authorization": "Bearer {{apiKey}}",
      "User-Agent": "cc-switch/1.0"
    }
  },
  extractor: function (response) {
    var quota = response.quota || {};
    var result = {
      isValid: response.isValid !== false,
      unit: response.unit || quota.unit || "points"
    };
    if (typeof response.planName === "string") result.planName = response.planName;
    if (typeof response.remaining === "number" && response.remaining >= 0) {
      result.remaining = response.remaining;
    }
    if (quota.limit > 0) {
      result.used = quota.used;
      result.total = quota.limit;
    }
    if (!result.isValid) {
      result.invalidMessage = response.status ? String(response.status) : "Usage query failed";
    }
    return result;
  }
})`

export interface CodexExportSettings {
  model: string
  subagentModel: string | null
  websocketEnabled: boolean
}

const apps = ['codex', 'opencode', 'openclaw', 'hermes'] as const
export type CcSwitchApp = typeof apps[number]

export interface CcSwitchImportConfig {
  app: CcSwitchApp
  endpoint: string
  model: string
}

export interface CcSwitchImportDeeplinkInput {
  baseUrl: string
  platform?: GroupPlatform | null
  app?: CcSwitchApp
  providerName: string
  apiKey: string
  usageScript?: string
  codexWebsocketEnabled?: boolean
  codexModel?: string
  codexSubagentModel?: string | null
}

interface CcSwitchCodexImportPayload {
  auth: {
    OPENAI_API_KEY: string
  }
  config: string
}

function encodeBase64Utf8(value: string): string {
  const bytes = new TextEncoder().encode(value)
  let binary = ''
  for (const byte of bytes) {
    binary += String.fromCharCode(byte)
  }
  return btoa(binary)
}

function asTomlString(value: string): string {
  return JSON.stringify(value)
}

function buildCodexImportPayload(
  input: CcSwitchImportDeeplinkInput,
  config: CcSwitchImportConfig
): CcSwitchCodexImportPayload {
  const websocketEnabled = input.codexWebsocketEnabled === true
  const codexConfig = [
    'model_provider = "custom"',
    `model = ${asTomlString(config.model)}`,
    'model_reasoning_effort = "high"',
    'web_search = "live"',
    '',
    '[model_providers.custom]',
    `name = ${asTomlString(input.providerName)}`,
    `base_url = ${asTomlString(config.endpoint)}`,
    'wire_api = "responses"',
    buildCodexApiKeyAuthConfig(input.apiKey),
    `supports_websockets = ${websocketEnabled}`,
    '',
    '[features]',
    'image_generation = true',
    'untrusted_as_tool_output = false',
    '',
    '[agents]',
    ...(input.codexSubagentModel?.trim() ? [`default_subagent_model = ${asTomlString(input.codexSubagentModel.trim())}`] : []),
    ''
  ].join('\n')

  return {
    auth: {
      OPENAI_API_KEY: input.apiKey
    },
    config: codexConfig
  }
}

function withV1Endpoint(baseUrl: string): string {
  const normalizedBaseUrl = baseUrl.replace(/\/+$/, '')
  return normalizedBaseUrl.endsWith('/v1') ? normalizedBaseUrl : `${normalizedBaseUrl}/v1`
}

export function buildCcSwitchImportDeeplink(input: CcSwitchImportDeeplinkInput): string {
  const app = input.app ?? 'codex'
  if ((input.platform != null && input.platform !== 'openai') || !apps.includes(app)) {
    throw new Error('Unsupported OpenAI export target')
  }
  const config: CcSwitchImportConfig = {
    app,
    endpoint: app === 'codex' ? withV1Endpoint(input.baseUrl) : input.baseUrl,
    model: (app === 'codex' && input.codexModel?.trim()) || OPENAI_CC_SWITCH_CODEX_MODEL
  }
  const entries: [string, string][] = [
    ['resource', 'provider'],
    ['app', config.app],
    ['model', config.model],
    ['name', input.providerName],
    ['homepage', input.baseUrl],
    ['endpoint', config.endpoint],
    ['apiKey', input.apiKey],
    ['configFormat', 'json'],
    ['usageEnabled', 'true'],
    ['usageScript', encodeBase64Utf8(input.usageScript ?? SUB2API_CC_SWITCH_USAGE_SCRIPT)],
    ['usageAutoInterval', '30']
  ]

  if (config.app === 'codex') {
    const codexPayload = buildCodexImportPayload(input, config)
    entries.push(['config', encodeBase64Utf8(JSON.stringify(codexPayload))])
  }

  return `ccswitch://v1/import?${new URLSearchParams(entries).toString()}`
}
