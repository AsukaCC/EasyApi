import { LiquidButton } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed, watch, nextTick } from '@/ui/state'
import AccountLoginFields from './AccountLoginFields'
import type { AccountLoginCredentials } from '@/api/admin/accountLogin'
import { parseAccountTotp } from '@/utils/accountTotp'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { adminAPI } from '@/api/admin'
import { useQuotaNotifyState } from '@/composables/useQuotaNotifyState'
import type {
  Account,
  Proxy,
  AdminGroup,
  Group,
  OpenAICompactMode,
  OpenAIResponsesMode,
  OpenAIEndpointCapability,
} from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import Icon from '@/components/icons/Icon'
import {
  OPENAI_IMAGE_SIZE_TIERS,
  applyOpenAIImageSizeTiersToExtra,
  readOpenAIImageSizeTiers,
  type OpenAIImageSizeTier,
} from './openaiImageSizeTiers'
import OpenAIResetCreditFields from './OpenAIResetCreditFields'
import { resetCreditExtra, resetCreditOptions } from './openaiResetCredit'
import {
  isCustomOpenAIBaseUrl,
  OPENAI_IGNORE_DEFAULT_SERVICE_TIER_DOWNGRADE_EXTRA_KEY as tierKey,
} from './openaiServiceTierBilling'
import OpenAIImageSizeTiersField from './OpenAIImageSizeTiersField'
import AccountProtectionPanel from './AccountProtectionPanel'
import ProxySelector from '@/components/common/ProxySelector'
import ProxyAdBanner from '@/components/common/ProxyAdBanner'
import GroupSelector from '@/components/common/GroupSelector'
import ModelWhitelistSelector from '@/components/account/ModelWhitelistSelector'
import QuotaLimitCard from '@/components/account/QuotaLimitCard'
import CnBaseUrlPresets from '@/components/account/CnBaseUrlPresets'
import OpenCodeAccountFields from '@/components/account/OpenCodeAccountFields'
import { readOpenCodeSettings, openCodeBaseUrl } from '@/components/account/openCodeCredentials'
import HeaderOverrideEditor from '@/components/account/HeaderOverrideEditor'
import UpstreamRequestIdHeaderField from '@/components/account/UpstreamRequestIdHeaderField'
import {
  applyHeaderOverride,
  applyInterceptWarmup,
  applyPlanType,
  buildPlanTypeOptions,
  cnSupportsNativeResponses,
  readPlanType,
  isHeaderOverrideCapable,
  splitHeaderOverridesObject,
  validateHeaderOverrideRows,
  defaultCNBaseUrl,
  isCNProviderPlatform,
  HEADER_OVERRIDE_ENABLED_CREDENTIAL_KEY,
  HEADER_OVERRIDES_CREDENTIAL_KEY,
  type CnAccountMode,
  type CnApiProtocol,
  type CnProviderPlatform,
  type HeaderOverrideRow,
} from '@/components/account/credentialsBuilder'
import {
  formatDateTime,
  formatDateTimeLocalInput,
  getBrowserTimeZone,
  parseDateTimeLocalInput,
} from '@/utils/format'
import { createStableObjectKeyResolver } from '@/utils/stableObjectKey'
import { VERTEX_LOCATION_SELECT_OPTIONS } from '@/constants/account'
import {
  OPENAI_WS_MODE_CTX_POOL,
  OPENAI_WS_MODE_OFF,
  OPENAI_WS_MODE_PASSTHROUGH,
  OPENAI_WS_MODE_HTTP_BRIDGE,
  isOpenAIWSModeEnabled,
  resolveOpenAIWSModeConcurrencyHintKey,
  type OpenAIWSMode,
  resolveOpenAIWSModeFromExtra,
} from '@/utils/openaiWsMode'
import {
  getPresetMappingsByPlatform,
  commonErrorCodes,
  buildModelMappingObject,
  buildModelReasoningEffortsObject,
  splitModelMappingObject,
} from '@/composables/useModelWhitelist'

import * as ui from '@/ui/view'

export default ui.view(
  'EditAccountModal',
  ['show', 'account', 'proxies', 'groups'],
  ['onClose', 'onUpdated'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      account: Account | null
      proxies: Proxy[]
      groups: AdminGroup[]
    }

    const props = ctx.inputs<Props>()
    const loginCredentials = ref<AccountLoginCredentials>({})
    const protectionAccount = ref<Account | null>(null)
    const protectionBusy = ref(false)
    const protectionManaged = computed(() => {
      const account = protectionAccount.value || props.account
      return account?.anti_degradation === true && account.protection_scope !== 'generic_v1'
    })
    function handleProtectionUpdated(account: Account) {
      protectionAccount.value = account
      const mode = account.extra?.codex_fingerprint_mode
      codexFingerprintMode.value = ['off', 'device', 'session', 'full'].includes(String(mode))
        ? (mode as CodexFingerprintMode)
        : 'off'
      tlsFingerprintEnabled.value = account.extra?.enable_tls_fingerprint === true
      tlsFingerprintProfileId.value = (account.extra?.tls_fingerprint_profile_id as string) || null
      emit('updated', account)
    }
    const emit = ctx.events<{
      close: []
      updated: [account: Account]
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const authStore = useAuthStore()
    const browserTimeZone = getBrowserTimeZone()

    // 可选分组 = 当前活跃分组 + 账号已绑定但已停用的分组，保证已停用分组仍可被移除。
    const selectableGroups = computed(() => {
      const groups = new Map<string, Group>(props.groups.map((group) => [group.id, group]))
      const assignedIds = new Set(props.account?.group_ids ?? [])
      for (const group of props.account?.groups ?? []) {
        if (assignedIds.has(group.id) && !groups.has(group.id)) {
          groups.set(group.id, group)
        }
      }
      return Array.from(groups.values())
    })

    // Spark 影子账号(parent_account_id 非空):代理恒继承母账号,不可独立编辑(外审 B/P1),
    // 故隐藏代理选择器。
    const isSparkShadow = computed(() => props.account?.parent_account_id != null)

    // Platform-specific hint for Base URL
    const baseUrlHint = computed(() => {
      if (!props.account) return t('admin.accounts.baseUrlHint')
      if (props.account.platform === 'openai') return t('admin.accounts.openai.baseUrlHint')
      return t('admin.accounts.baseUrlHint')
    })

    const bedrockPresets = computed(() => getPresetMappingsByPlatform('bedrock'))

    // Model mapping type
    interface ModelMapping {
      from: string
      to: string
      reasoning_effort?: string
    }

    interface TempUnschedRuleForm {
      scope?: '' | 'account' | 'model'
      error_code: number | null
      keywords: string
      duration_minutes: number | null
      description: string
    }

    // State
    const submitting = ref(false)
    const editBaseUrl = ref('https://api.anthropic.com')
    const openCodeSettings = ref(readOpenCodeSettings())
    const editApiKey = ref('')

    // ── 国产供应商（Kimi / Zhipu / DeepSeek / MiniMax）account_mode / api_protocol 编辑 ──
    // account_mode 决定额度/余额监控路径，api_protocol 决定转发端点与格式；
    // 二者均可修正（早期创建的账号可能存错默认值），切换时重置 base_url 预置。
    const isCNApiKeyAccount = computed(
      () => props.account?.type === 'apikey' && isCNProviderPlatform(props.account.platform),
    )
    // CnBaseUrlPresets 的 platform prop 是平台字面量联合类型，模板里不能写
    // `as` 断言（其中的 `|` 会被 eslint 误判为 旧模板过滤器 语法），经此 computed 传递。
    const cnPresetPlatform = computed<CnProviderPlatform>(() => {
      const platform = props.account?.platform
      if (platform && isCNProviderPlatform(platform)) {
        return platform
      }
      return 'kimi'
    })
    const editApiProtocol = ref<CnApiProtocol>('chat_completions')
    const editAccountMode = ref<CnAccountMode>('payg')
    const editZhipuOrganization = ref('')
    const editZhipuProject = ref('')
    // 回填窗口标志：syncFormFromAccount 会同步改写 editAccountMode / editApiProtocol，
    // 而 watcher（pre-flush）在同步代码执行完之后才触发——若不抑制，会把刚恢复的
    // 存储版 base_url（可能是用户自定义/中转地址）覆盖为官方预设并在下次保存时持久化。
    // nextTick 后解除，此后用户主动切换模式/协议仍正常联动重置。
    const syncingForm = ref(false)
    const cnAccountModeOptions = computed<Array<{ value: CnAccountMode; labelKey: 'payg' | 'coding' }>>(
      () => {
        // DeepSeek 无 coding 套餐（与创建弹窗一致），仅保留按量付费。
        if (props.account?.platform === 'deepseek') {
          return [{ value: 'payg', labelKey: 'payg' }]
        }
        return [
          { value: 'payg', labelKey: 'payg' },
          { value: 'coding', labelKey: 'coding' },
        ]
      },
    )
    const cnProtocolOptions = computed<Array<{ value: CnApiProtocol; labelKey: string }>>(() => {
      const opts: Array<{ value: CnApiProtocol; labelKey: string }> = [
        { value: 'chat_completions', labelKey: 'chatCompletions' },
        { value: 'anthropic', labelKey: 'anthropic' },
      ]
      if (cnSupportsNativeResponses(props.account?.platform ?? '')) {
        opts.push({ value: 'responses', labelKey: 'responses' })
      }
      return opts
    })
    watch(editApiProtocol, (protocol) => {
      if (!isCNApiKeyAccount.value || syncingForm.value) return
      editBaseUrl.value = defaultCNBaseUrl(props.account!.platform, editAccountMode.value, protocol)
    })
    watch(editAccountMode, (mode) => {
      if (!isCNApiKeyAccount.value || syncingForm.value) return
      // deepseek 无 coding 套餐：防御性回退（UI 已隐藏该选项）。
      const effectiveMode = props.account!.platform === 'deepseek' && mode === 'coding' ? 'payg' : mode
      if (effectiveMode !== mode) {
        editAccountMode.value = effectiveMode
        return
      }
      editBaseUrl.value = defaultCNBaseUrl(props.account!.platform, mode, editApiProtocol.value)
    })
    const cnProtocolDescKey = computed(
      () =>
        cnProtocolOptions.value.find((o) => o.value === editApiProtocol.value)?.labelKey ?? 'chatCompletions',
    )
    // 点击预设端点：回填 base url 与对应模式/协议。
    function onCnPresetSelect(preset: { mode: CnAccountMode; protocol: CnApiProtocol; url: string }) {
      editAccountMode.value = preset.mode
      editApiProtocol.value = preset.protocol
      editBaseUrl.value = preset.url
    }
    // Bedrock credentials
    const editBedrockAccessKeyId = ref('')
    const editBedrockSecretAccessKey = ref('')
    const editBedrockSessionToken = ref('')
    const editBedrockRegion = ref('')
    const editBedrockForceGlobal = ref(false)
    const editBedrockApiKeyValue = ref('')
    const editVertexProjectId = ref('')
    const isVertexAPIKeyMode = computed(
      () =>
        props.account?.platform === 'gemini' &&
        props.account?.type === 'service_account' &&
        props.account.credentials?.auth_mode === 'apikey',
    )
    const editVertexClientEmail = ref('')
    const editVertexLocation = ref('us-central1')
    const isBedrockAPIKeyMode = computed(
      () =>
        props.account?.type === 'bedrock' &&
        (props.account?.credentials as Record<string, unknown>)?.auth_mode === 'apikey',
    )
    const modelMappings = ref<ModelMapping[]>([])
    const openAICompactModelMappings = ref<ModelMapping[]>([])
    const modelRestrictionMode = ref<'whitelist' | 'mapping'>('whitelist')
    const allowedModels = ref<string[]>([])
    const DEFAULT_POOL_MODE_RETRY_COUNT = 3
    const MAX_POOL_MODE_RETRY_COUNT = 10
    const DEFAULT_POOL_MODE_RETRY_STATUS_CODES = [401, 403, 429]
    const poolModeEnabled = ref(false)
    const poolModeRetryCount = ref(DEFAULT_POOL_MODE_RETRY_COUNT)
    const poolModeRetryStatusCodesInput = ref('')

    function parsePoolModeRetryStatusCodes(input: string): number[] {
      if (!input || !input.trim()) return []
      const seen = new Set<number>()
      const out: number[] = []
      for (const token of input.split(/[,\s]+/)) {
        const trimmed = token.trim()
        if (!trimmed) continue
        const n = Number(trimmed)
        if (!Number.isFinite(n) || !Number.isInteger(n)) continue
        if (n < 100 || n > 599) continue
        if (seen.has(n)) continue
        seen.add(n)
        out.push(n)
      }
      return out.sort((a, b) => a - b)
    }

    function formatPoolModeRetryStatusCodes(value: unknown): string {
      if (!Array.isArray(value)) return ''
      const out: number[] = []
      const seen = new Set<number>()
      for (const v of value) {
        const n = typeof v === 'string' ? Number(v.trim()) : Number(v)
        if (!Number.isFinite(n) || !Number.isInteger(n)) continue
        if (n < 100 || n > 599) continue
        if (seen.has(n)) continue
        seen.add(n)
        out.push(n)
      }
      return out.sort((a, b) => a - b).join(', ')
    }
    const customErrorCodesEnabled = ref(false)
    const selectedErrorCodes = ref<number[]>([])
    const customErrorCodeInput = ref<number | null>(null)
    const headerOverrideEnabled = ref(false)
    const headerOverrideRows = ref<HeaderOverrideRow[]>([])

    const headerOverrideCapable = computed(
      () => !!props.account && isHeaderOverrideCapable(props.account.platform, props.account.type),
    )

    const interceptWarmupRequests = ref(false)
    const autoPauseOnExpired = ref(false)
    const autoPause5hThreshold = ref<number | null>(null)
    const autoPause7dThreshold = ref<number | null>(null)
    const autoPause5hDisabled = ref(false)
    const autoPause7dDisabled = ref(false)
    const upstreamBillingAutoProbeEnabled = ref(false)
    const upstreamBillingRateSyncEnabled = ref(false)
    // 上游请求标识：直接上游声明请求 ID 的响应头名，留空不记录。
    const upstreamRequestIdHeader = ref('')
    const readUpstreamRequestIdHeader = (extra: unknown): string => {
      const value = (extra as Record<string, unknown> | undefined)?.upstream_request_id_header
      return typeof value === 'string' ? value : ''
    }
    const tempUnschedEnabled = ref(false)
    const accountSchedulingThresholdOverrideEnabled = ref(false)
    const accountSchedulingThresholdOverrideValue = ref(100)
    const ACCOUNT_SCHEDULING_THRESHOLD_CREDENTIAL_KEY = 'account_scheduling_threshold'
    const supportsAccountSchedulingThresholdOverride = computed(() =>
      supportsAccountSchedulingThresholdOverridePlatform(props.account?.platform),
    )
    const tempUnschedRules = ref<TempUnschedRuleForm[]>([])
    const getModelMappingKey = createStableObjectKeyResolver<ModelMapping>('edit-model-mapping')
    const getOpenAICompactModelMappingKey = createStableObjectKeyResolver<ModelMapping>(
      'edit-openai-compact-model-mapping',
    )
    const getTempUnschedRuleKey = createStableObjectKeyResolver<TempUnschedRuleForm>('edit-temp-unsched-rule')

    // Quota control state (Anthropic OAuth/SetupToken only)
    const windowCostEnabled = ref(false)
    const windowCostLimit = ref<number | null>(null)
    const windowCostStickyReserve = ref<number | null>(null)
    const sessionLimitEnabled = ref(false)
    const maxSessions = ref<number | null>(null)
    const sessionIdleTimeout = ref<number | null>(null)
    const rpmLimitEnabled = ref(false)
    const baseRpm = ref<number | null>(null)
    const rpmStrategy = ref<'tiered' | 'sticky_exempt'>('tiered')
    const rpmStickyBuffer = ref<number | null>(null)
    const userMsgQueueMode = ref('')
    const umqModeOptions = computed(() => [
      { value: '', label: t('admin.accounts.quotaControl.rpmLimit.umqModeOff') },
      { value: 'throttle', label: t('admin.accounts.quotaControl.rpmLimit.umqModeThrottle') },
      { value: 'serialize', label: t('admin.accounts.quotaControl.rpmLimit.umqModeSerialize') },
    ])
    const tlsFingerprintEnabled = ref(false)
    const tlsFingerprintProfileId = ref<string | null>(null)
    const tlsFingerprintProfiles = ref<{ id: string; name: string }[]>([])
    const sessionIdMaskingEnabled = ref(false)
    const cacheTTLOverrideEnabled = ref(false)
    const cacheTTLOverrideTarget = ref<string>('5m')
    const customBaseUrlEnabled = ref(false)
    const customBaseUrl = ref('')

    // OpenAI 自动透传开关（OAuth/API Key）
    const openaiPassthroughEnabled = ref(false)
    // OpenAI Codex namespace 工具摊平兼容开关（仅 OAuth），缺省关闭即原样保留
    const openaiFlattenNamespacesEnabled = ref(false)
    const resetOptions = ref(resetCreditOptions())
    const ignoreDefaultTier = ref(false)
    watch(editBaseUrl, () => {
      if (!syncingForm.value) ignoreDefaultTier.value = false
    })
    const openAILongContextBillingEnabled = ref(false)
    // OpenAI 订阅档位（Plus/Pro/Free）手动覆盖值,存于 credentials.plan_type;'' 表示清空/自动识别
    const editPlanType = ref<string>('')
    const openAICompactMode = ref<OpenAICompactMode>('auto')
    const openAIResponsesMode = ref<OpenAIResponsesMode>('auto')
    // Images 非流式响应缺 b64_json 时由网关下载 url 回填（仅 OpenAI API Key）。
    const openAIImagesUrlToB64JsonEnabled = ref(false)
    const openAIImageSizeTiers = ref<OpenAIImageSizeTier[]>([...OPENAI_IMAGE_SIZE_TIERS])
    const openAIEndpointCapabilities = ref<OpenAIEndpointCapability[]>(['chat_completions', 'embeddings'])
    const openaiOAuthResponsesWebSocketV2Mode = ref<OpenAIWSMode>(OPENAI_WS_MODE_OFF)
    const openaiAPIKeyResponsesWebSocketV2Mode = ref<OpenAIWSMode>(OPENAI_WS_MODE_OFF)
    const codexCLIOnlyEnabled = ref(false)
    const codexCLIOnlyAppServerEnabled = ref(false)
    const strictMode = ref(false)
    type CodexFingerprintMode = 'off' | 'device' | 'session' | 'full'
    const codexFingerprintMode = ref<CodexFingerprintMode>('off')
    type CodexImageToolMode = 'inherit' | 'enabled' | 'disabled' | 'block'
    const codexImageToolMode = ref<CodexImageToolMode>('inherit')
    type AnthropicAPIKeyAuthScheme = 'x_api_key' | 'authorization_bearer'
    const anthropicPassthroughEnabled = ref(false)
    const anthropicAPIKeyAuthScheme = ref<AnthropicAPIKeyAuthScheme>('x_api_key')
    const webSearchEmulationMode = ref('default')
    const webSearchGlobalEnabled = ref(false)
    const {
      globalEnabled: quotaNotifyGlobalEnabled,
      state: quotaNotifyState,
      loadGlobalState: loadQuotaNotifyGlobal,
      loadFromExtra: loadQuotaNotifyFromExtra,
      writeToExtra: writeQuotaNotifyToExtra,
      reset: resetQuotaNotify,
    } = useQuotaNotifyState()

    function loadGlobalFeatureStates() {
      adminAPI.settings
        .getWebSearchEmulationConfig()
        .then((cfg) => {
          webSearchGlobalEnabled.value = cfg?.enabled === true && (cfg?.providers?.length ?? 0) > 0
        })
        .catch(() => {
          webSearchGlobalEnabled.value = false
        })
      loadQuotaNotifyGlobal()
    }
    const editQuotaLimit = ref<number | null>(null)
    const editQuotaDailyLimit = ref<number | null>(null)
    const editQuotaWeeklyLimit = ref<number | null>(null)
    const editDailyResetMode = ref<'rolling' | 'fixed' | null>(null)
    const editDailyResetHour = ref<number | null>(null)
    const editWeeklyResetMode = ref<'rolling' | 'fixed' | null>(null)
    const editWeeklyResetDay = ref<number | null>(null)
    const editWeeklyResetHour = ref<number | null>(null)
    const editResetTimezone = ref<string | null>(null)
    const codexFingerprintModeOptions = computed(() => [
      { value: 'off' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintOff') },
      { value: 'device' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintDevice') },
      { value: 'session' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintSession') },
      { value: 'full' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintFull') },
    ])

    const openAIWSModeOptions = computed(() => [
      { value: OPENAI_WS_MODE_OFF, label: t('admin.accounts.openai.wsModeOff') },
      { value: OPENAI_WS_MODE_CTX_POOL, label: t('admin.accounts.openai.wsModeCtxPool') },
      { value: OPENAI_WS_MODE_PASSTHROUGH, label: t('admin.accounts.openai.wsModePassthrough') },
      { value: OPENAI_WS_MODE_HTTP_BRIDGE, label: t('admin.accounts.openai.wsModeHttpBridge') },
    ])
    const openaiResponsesWebSocketV2Mode = computed({
      get: () => {
        if (props.account?.type === 'apikey') {
          return openaiAPIKeyResponsesWebSocketV2Mode.value
        }
        return openaiOAuthResponsesWebSocketV2Mode.value
      },
      set: (mode: OpenAIWSMode) => {
        if (props.account?.type === 'apikey') {
          openaiAPIKeyResponsesWebSocketV2Mode.value = mode
          return
        }
        openaiOAuthResponsesWebSocketV2Mode.value = mode
      },
    })
    const openAIWSModeConcurrencyHintKey = computed(() =>
      resolveOpenAIWSModeConcurrencyHintKey(openaiResponsesWebSocketV2Mode.value),
    )
    const codexImageToolOptions = computed<
      Array<{
        value: CodexImageToolMode
        label: string
        description: string
        selectedCardClass: string
        selectedDotClass: string
      }>
    >(() => [
      {
        value: 'inherit',
        label: t('admin.accounts.openai.codexImageToolInherit'),
        description: t('admin.accounts.openai.codexImageToolInheritDesc'),
        selectedCardClass: 'components-account-edit-account-modal__state',
        selectedDotClass: 'components-account-edit-account-modal__state-2',
      },
      {
        value: 'disabled',
        label: t('admin.accounts.openai.codexImageToolDisabled'),
        description: t('admin.accounts.openai.codexImageToolDisabledDesc'),
        selectedCardClass: 'components-account-edit-account-modal__state-5',
        selectedDotClass: 'components-account-edit-account-modal__state-6',
      },
      {
        value: 'block',
        label: t('admin.accounts.openai.codexImageToolBlock'),
        description: t('admin.accounts.openai.codexImageToolBlockDesc'),
        selectedCardClass: 'components-account-edit-account-modal__state-7',
        selectedDotClass: 'components-account-edit-account-modal__state-8',
      },
    ])
    const codexImageToolBadgeLabel = computed(() => {
      switch (codexImageToolMode.value) {
        case 'enabled':
          return t('admin.accounts.openai.codexImageToolBadgeEnabled')
        case 'disabled':
          return t('admin.accounts.openai.codexImageToolBadgeDisabled')
        case 'block':
          return t('admin.accounts.openai.codexImageToolBadgeBlock')
        default:
          return t('admin.accounts.openai.codexImageToolBadgeInherit')
      }
    })
    const codexImageToolBadgeClass = computed(() => {
      switch (codexImageToolMode.value) {
        case 'enabled':
          return 'components-account-edit-account-modal__state-9'
        case 'disabled':
          return 'components-account-edit-account-modal__state-10'
        case 'block':
          return 'components-account-edit-account-modal__state-11'
        default:
          return 'components-account-edit-account-modal__state-12'
      }
    })
    const openAICompactModeOptions = computed(() => [
      { value: 'auto', label: t('admin.accounts.openai.compactModeAuto') },
      { value: 'force_on', label: t('admin.accounts.openai.compactModeForceOn') },
      { value: 'force_off', label: t('admin.accounts.openai.compactModeForceOff') },
    ])
    // OpenAI 订阅档位手动覆盖选项(清空 + Plus/Pro/Free;别名/自定义值友好显示且保留 canonical)
    const planTypeOptions = computed(() =>
      buildPlanTypeOptions(editPlanType.value, t('admin.accounts.openai.planTypeClear')),
    )
    const openAIResponsesModeOptions = computed(() => [
      { value: 'auto', label: t('admin.accounts.openai.responsesModeAuto') },
      { value: 'force_responses', label: t('admin.accounts.openai.responsesModeForceResponses') },
      {
        value: 'force_chat_completions',
        label: t('admin.accounts.openai.responsesModeForceChatCompletions'),
      },
    ])
    const openAITextEndpointCapabilityLabel = computed(() => {
      if (openAIResponsesMode.value === 'force_responses') {
        return t('admin.accounts.openai.capabilityResponses')
      }
      if (openAIResponsesMode.value === 'force_chat_completions') {
        return t('admin.accounts.openai.capabilityChatCompletions')
      }
      const extra = props.account?.extra as Record<string, unknown> | undefined
      if (extra?.openai_responses_supported === true) {
        return t('admin.accounts.openai.capabilityResponsesAuto')
      }
      if (extra?.openai_responses_supported === false) {
        return t('admin.accounts.openai.capabilityChatCompletionsAuto')
      }
      return t('admin.accounts.openai.capabilityTextAuto')
    })
    const openAIEndpointCapabilityOptions = computed<{ value: OpenAIEndpointCapability; label: string }[]>(
      () => [
        { value: 'chat_completions', label: openAITextEndpointCapabilityLabel.value },
        { value: 'embeddings', label: t('admin.accounts.openai.capabilityEmbeddings') },
      ],
    )
    const openAITextGenerationCapabilityEnabled = computed(() =>
      openAIEndpointCapabilities.value.includes('chat_completions'),
    )

    const normalizeOpenAIEndpointCapabilities = (values: OpenAIEndpointCapability[]) => {
      const allowed: OpenAIEndpointCapability[] = ['chat_completions', 'embeddings']
      const selected = allowed.filter((value) => values.includes(value))
      return selected.length > 0 ? selected : allowed
    }

    const readOpenAIEndpointCapabilities = (
      credentials?: Record<string, unknown>,
    ): OpenAIEndpointCapability[] => {
      const raw = credentials?.openai_capabilities
      if (Array.isArray(raw)) {
        return normalizeOpenAIEndpointCapabilities(
          raw.filter(
            (value): value is OpenAIEndpointCapability =>
              value === 'chat_completions' || value === 'embeddings',
          ),
        )
      }
      if (raw !== null && typeof raw === 'object') {
        const capabilityMap = raw as Record<string, unknown>
        return normalizeOpenAIEndpointCapabilities(
          openAIEndpointCapabilityOptions.value
            .map((option) => option.value)
            .filter((value) => capabilityMap[value] === true),
        )
      }
      return ['chat_completions', 'embeddings']
    }

    const toggleOpenAIEndpointCapability = (capability: OpenAIEndpointCapability, event?: Event) => {
      if (openAIEndpointCapabilities.value.includes(capability)) {
        if (openAIEndpointCapabilities.value.length <= 1) {
          const input = event?.target as HTMLInputElement | null
          if (input) input.checked = true
          return
        }
        openAIEndpointCapabilities.value = openAIEndpointCapabilities.value.filter(
          (value) => value !== capability,
        )
        if (!openAITextGenerationCapabilityEnabled.value) {
          openAIResponsesMode.value = 'auto'
        }
        return
      }
      openAIEndpointCapabilities.value = normalizeOpenAIEndpointCapabilities([
        ...openAIEndpointCapabilities.value,
        capability,
      ])
    }

    const applyOpenAIEndpointCapabilities = (credentials: Record<string, unknown>) => {
      const capabilities = normalizeOpenAIEndpointCapabilities(openAIEndpointCapabilities.value)
      if (capabilities.length === 2) {
        delete credentials.openai_capabilities
        return
      }
      credentials.openai_capabilities = capabilities
    }
    const normalizeOpenAIResponsesMode = (mode: unknown): OpenAIResponsesMode => {
      if (mode === 'force_responses' || mode === 'force_chat_completions') {
        return mode
      }
      return 'auto'
    }
    const isOpenAIModelRestrictionDisabled = computed(
      () => props.account?.platform === 'openai' && openaiPassthroughEnabled.value,
    )
    const openAIResponsesStatusKey = computed(() => {
      if (openAIResponsesMode.value === 'force_responses') {
        return 'admin.accounts.openai.responsesStatusForcedResponses'
      }
      if (openAIResponsesMode.value === 'force_chat_completions') {
        return 'admin.accounts.openai.responsesStatusForcedChatCompletions'
      }
      const extra = props.account?.extra as Record<string, unknown> | undefined
      if (extra?.openai_responses_supported === true) {
        return 'admin.accounts.openai.responsesStatusAutoSupported'
      }
      if (extra?.openai_responses_supported === false) {
        return 'admin.accounts.openai.responsesStatusAutoUnsupported'
      }
      return 'admin.accounts.openai.responsesStatusAutoUnknown'
    })
    const openAICompactStatusKey = computed(() => {
      const extra = props.account?.extra as Record<string, unknown> | undefined
      if (!props.account || props.account.platform !== 'openai') return ''
      const mode = typeof extra?.openai_compact_mode === 'string' ? extra.openai_compact_mode : 'auto'
      if (mode === 'force_on') return 'admin.accounts.openai.compactSupported'
      if (mode === 'force_off') return 'admin.accounts.openai.compactUnsupported'
      if (typeof extra?.openai_compact_supported === 'boolean') {
        return extra.openai_compact_supported
          ? 'admin.accounts.openai.compactSupported'
          : 'admin.accounts.openai.compactUnsupported'
      }
      return 'admin.accounts.openai.compactAuto'
    })

    // Computed: current preset mappings based on platform
    const presetMappings = computed(() => getPresetMappingsByPlatform(props.account?.platform || 'openai'))
    const tempUnschedPresets = computed(() => [
      {
        label: t('admin.accounts.tempUnschedulable.presets.overloadLabel'),
        rule: {
          error_code: 529,
          keywords: 'overloaded, too many',
          duration_minutes: 60,
          description: t('admin.accounts.tempUnschedulable.presets.overloadDesc'),
        },
      },
      {
        label: t('admin.accounts.tempUnschedulable.presets.rateLimitLabel'),
        rule: {
          error_code: 429,
          keywords: 'rate limit, too many requests',
          duration_minutes: 10,
          description: t('admin.accounts.tempUnschedulable.presets.rateLimitDesc'),
        },
      },
      {
        label: t('admin.accounts.tempUnschedulable.presets.unavailableLabel'),
        rule: {
          error_code: 503,
          keywords: 'unavailable, maintenance',
          duration_minutes: 30,
          description: t('admin.accounts.tempUnschedulable.presets.unavailableDesc'),
        },
      },
    ])
    const defaultBaseUrl = computed(() => 'https://api.openai.com')

    const form = reactive({
      name: '',
      notes: '',
      proxy_id: null as string | null,
      concurrency: 1,
      load_factor: null as number | null,
      priority: 1,
      rate_multiplier: 1,
      status: 'active' as 'active' | 'inactive' | 'error',
      group_ids: [] as string[],
      expires_at: null as number | null,
    })

    const handleUpstreamBillingRateSyncChange = (enabled: boolean) => {
      upstreamBillingRateSyncEnabled.value = enabled
      if (enabled) {
        upstreamBillingAutoProbeEnabled.value = true
      }
    }

    const handleUpstreamBillingAutoProbeChange = (enabled: boolean) => {
      upstreamBillingAutoProbeEnabled.value = enabled
      if (!enabled) {
        upstreamBillingRateSyncEnabled.value = false
      }
    }

    const statusOptions = computed(() => {
      const options = [
        { value: 'active', label: t('common.active') },
        { value: 'inactive', label: t('common.inactive') },
      ]
      if (form.status === 'error') {
        options.push({ value: 'error', label: t('admin.accounts.status.error') })
      }
      return options
    })

    const expiresAtInput = computed({
      get: () => formatDateTimeLocal(form.expires_at),
      set: (value: string) => {
        form.expires_at = parseDateTimeLocal(value)
      },
    })

    // Watchers
    const normalizePoolModeRetryCount = (value: number) => {
      if (!Number.isFinite(value)) {
        return DEFAULT_POOL_MODE_RETRY_COUNT
      }
      const normalized = Math.trunc(value)
      if (normalized < 0) {
        return 0
      }
      if (normalized > MAX_POOL_MODE_RETRY_COUNT) {
        return MAX_POOL_MODE_RETRY_COUNT
      }
      return normalized
    }

    const loadModelRestrictionFromMapping = (
      rawMapping?: Record<string, unknown>,
      rawReasoningEfforts?: Record<string, unknown>,
    ) => {
      const parsed = splitModelMappingObject(rawMapping, rawReasoningEfforts)
      allowedModels.value = parsed.allowedModels
      modelMappings.value = parsed.modelMappings
      modelRestrictionMode.value =
        parsed.modelMappings.length > 0 && parsed.allowedModels.length === 0 ? 'mapping' : 'whitelist'
    }

    const buildModelRestrictionMapping = () =>
      buildModelMappingObject('combined', allowedModels.value, modelMappings.value)

    const applyOpenAIModelReasoningEffortCredentials = (credentials: Record<string, unknown>) => {
      const rawMapping = credentials.model_mapping
      if (!rawMapping || typeof rawMapping !== 'object' || Array.isArray(rawMapping)) {
        delete credentials.model_reasoning_efforts
        return
      }

      const modelMapping = rawMapping as Record<string, unknown>
      const configuredEfforts = buildModelReasoningEffortsObject(modelMappings.value)
      const reasoningEfforts = Object.fromEntries(
        Object.entries(configuredEfforts || {}).filter(([model]) => model in modelMapping),
      )
      if (Object.keys(reasoningEfforts).length > 0) {
        credentials.model_reasoning_efforts = reasoningEfforts
      } else {
        delete credentials.model_reasoning_efforts
      }
    }

    const applyOpenAIModelMappingCredentials = (credentials: Record<string, unknown>) => {
      const shouldApplyModelMapping = !openaiPassthroughEnabled.value

      if (shouldApplyModelMapping) {
        credentials.model_mapping = buildModelRestrictionMapping() ?? {}
      } else if (!credentials.model_mapping) {
        delete credentials.model_mapping
      }
      applyOpenAIModelReasoningEffortCredentials(credentials)

      const compactModelMapping = buildModelMappingObject('mapping', [], openAICompactModelMappings.value)
      if (compactModelMapping) {
        credentials.compact_model_mapping = compactModelMapping
      } else {
        delete credentials.compact_model_mapping
      }
    }

    const syncFormFromAccount = (newAccount: Account | null) => {
      if (!newAccount) {
        return
      }
      // 进入回填窗口：抑制 CN 模式/协议 watcher 联动重置 base_url（见 syncingForm 注释）。
      syncingForm.value = true
      void nextTick(() => {
        syncingForm.value = false
      })
      form.name = newAccount.name
      loginCredentials.value = {}
      form.notes = newAccount.notes || ''
      form.proxy_id = newAccount.proxy_id ?? null
      form.concurrency = newAccount.concurrency
      form.load_factor = newAccount.load_factor ?? null
      form.priority = newAccount.priority
      form.rate_multiplier = newAccount.rate_multiplier ?? 1
      form.status =
        newAccount.status === 'active' || newAccount.status === 'inactive' || newAccount.status === 'error'
          ? newAccount.status
          : 'active'
      form.group_ids = newAccount.group_ids || []
      form.expires_at = newAccount.expires_at ?? null

      // Load intercept warmup requests setting (applies to all account types)
      const credentials = newAccount.credentials as Record<string, unknown> | undefined
      interceptWarmupRequests.value = credentials?.intercept_warmup_requests === true
      autoPauseOnExpired.value = newAccount.auto_pause_on_expired === true
      editVertexProjectId.value = ''
      editVertexClientEmail.value = ''
      editVertexLocation.value = 'us-central1'
      editZhipuOrganization.value = ''
      editZhipuProject.value = ''
      const extra = newAccount.extra as Record<string, unknown> | undefined
      openAIImageSizeTiers.value = readOpenAIImageSizeTiers(extra)
      upstreamRequestIdHeader.value = readUpstreamRequestIdHeader(extra)
      autoPause5hThreshold.value =
        typeof extra?.auto_pause_5h_threshold === 'number' ? extra.auto_pause_5h_threshold * 100 : null
      autoPause7dThreshold.value =
        typeof extra?.auto_pause_7d_threshold === 'number' ? extra.auto_pause_7d_threshold * 100 : null
      autoPause5hDisabled.value = extra?.auto_pause_5h_disabled === true
      autoPause7dDisabled.value = extra?.auto_pause_7d_disabled === true
      upstreamBillingAutoProbeEnabled.value = extra?.upstream_billing_probe_enabled === true
      upstreamBillingRateSyncEnabled.value =
        upstreamBillingAutoProbeEnabled.value && extra?.upstream_billing_rate_sync_enabled === true

      // Load OpenAI passthrough toggle (OpenAI OAuth/SetupToken/API Key)
      openaiPassthroughEnabled.value = false
      openaiFlattenNamespacesEnabled.value = false
      openAILongContextBillingEnabled.value = false
      editPlanType.value = ''
      openAICompactMode.value = 'auto'
      openAIResponsesMode.value = 'auto'
      openAIImagesUrlToB64JsonEnabled.value = false
      openAIEndpointCapabilities.value = ['chat_completions', 'embeddings']
      openAICompactModelMappings.value = []
      openaiOAuthResponsesWebSocketV2Mode.value = OPENAI_WS_MODE_OFF
      openaiAPIKeyResponsesWebSocketV2Mode.value = OPENAI_WS_MODE_OFF
      codexCLIOnlyEnabled.value = false
      codexCLIOnlyAppServerEnabled.value = false
      strictMode.value = extra?.request_integrity_mode === 'enforce'
      codexFingerprintMode.value = 'off'
      codexImageToolMode.value = 'inherit'
      anthropicPassthroughEnabled.value = false
      anthropicAPIKeyAuthScheme.value = 'x_api_key'
      webSearchEmulationMode.value = 'default'
      if (
        newAccount.platform === 'openai' &&
        (newAccount.type === 'oauth' || newAccount.type === 'setup-token' || newAccount.type === 'apikey')
      ) {
        openaiPassthroughEnabled.value =
          extra?.openai_passthrough === true || extra?.openai_oauth_passthrough === true
        openaiFlattenNamespacesEnabled.value =
          newAccount.type === 'oauth' && extra?.openai_responses_flatten_namespaces === true
        resetOptions.value = resetCreditOptions(extra)
        ignoreDefaultTier.value = extra?.[tierKey] === true
        const longContextBillingValue = extra?.openai_long_context_billing_enabled
        openAILongContextBillingEnabled.value = longContextBillingValue === true
        openAIImagesUrlToB64JsonEnabled.value =
          newAccount.type === 'apikey' && extra?.images_url_to_b64_json === true
        // plan_type 手动覆盖仅 OAuth 有实际调度语义(IsOpenAIChatGPTSubscription 要求 oauth),故只对 oauth 回填
        editPlanType.value =
          newAccount.type === 'oauth'
            ? readPlanType(newAccount.credentials as Record<string, unknown> | undefined)
            : ''
        openAICompactMode.value = (extra?.openai_compact_mode as OpenAICompactMode) || 'auto'
        if (newAccount.type === 'apikey') {
          openAIResponsesMode.value = normalizeOpenAIResponsesMode(extra?.openai_responses_mode)
          openAIEndpointCapabilities.value = readOpenAIEndpointCapabilities(
            newAccount.credentials as Record<string, unknown> | undefined,
          )
          if (!openAITextGenerationCapabilityEnabled.value) {
            openAIResponsesMode.value = 'auto'
          }
        }
        const codexImageGenerationBridgeValue =
          typeof extra?.codex_image_generation_bridge === 'boolean'
            ? extra.codex_image_generation_bridge
            : extra?.codex_image_generation_bridge_enabled
        if (extra?.codex_image_generation_explicit_tool_policy === 'strip') {
          codexImageToolMode.value = 'block'
        } else if (codexImageGenerationBridgeValue === true) {
          codexImageToolMode.value = 'disabled'
        } else if (codexImageGenerationBridgeValue === false) {
          codexImageToolMode.value = 'disabled'
        }
        openaiOAuthResponsesWebSocketV2Mode.value = resolveOpenAIWSModeFromExtra(extra, {
          modeKey: 'openai_oauth_responses_websockets_v2_mode',
          enabledKey: 'openai_oauth_responses_websockets_v2_enabled',
          fallbackEnabledKeys: ['responses_websockets_v2_enabled', 'openai_ws_enabled'],
          defaultMode: OPENAI_WS_MODE_OFF,
        })
        openaiAPIKeyResponsesWebSocketV2Mode.value = resolveOpenAIWSModeFromExtra(extra, {
          modeKey: 'openai_apikey_responses_websockets_v2_mode',
          enabledKey: 'openai_apikey_responses_websockets_v2_enabled',
          fallbackEnabledKeys: ['responses_websockets_v2_enabled', 'openai_ws_enabled'],
          defaultMode: OPENAI_WS_MODE_OFF,
        })
        if (newAccount.type === 'oauth' || newAccount.type === 'setup-token') {
          codexCLIOnlyEnabled.value = extra?.codex_cli_only === true
          codexCLIOnlyAppServerEnabled.value = extra?.codex_cli_only_allow_app_server === true
        }
        if (newAccount.type === 'oauth') {
          const fpMode = extra?.codex_fingerprint_mode as string | undefined
          // 缺省/非法值按 off 呈现，与后端 GetCodexFingerprintMode 的 opt-in 语义一致（#5610）
          codexFingerprintMode.value = ['off', 'device', 'session', 'full'].includes(fpMode || '')
            ? (fpMode as CodexFingerprintMode)
            : 'off'
        }
        const credentials = newAccount.credentials as Record<string, unknown> | undefined
        const compactMappings = credentials?.compact_model_mapping as Record<string, string> | undefined
        if (compactMappings && typeof compactMappings === 'object') {
          openAICompactModelMappings.value = Object.entries(compactMappings).map(([from, to]) => ({
            from,
            to,
          }))
        }
      }
      if (newAccount.platform === 'anthropic' && newAccount.type === 'apikey') {
        anthropicPassthroughEnabled.value = extra?.anthropic_passthrough === true
        anthropicAPIKeyAuthScheme.value =
          extra?.anthropic_apikey_auth_scheme === 'authorization_bearer'
            ? 'authorization_bearer'
            : 'x_api_key'
        // 三态：string "default"/"enabled"/"disabled"，向后兼容旧 bool
        const wsVal = extra?.web_search_emulation
        if (wsVal === 'enabled' || wsVal === 'disabled') {
          webSearchEmulationMode.value = wsVal
        } else if (wsVal === true) {
          webSearchEmulationMode.value = 'enabled'
        } else {
          webSearchEmulationMode.value = 'default'
        }
      }

      // Load quota limit for apikey/bedrock accounts (bedrock quota is also loaded in its own branch above)
      if (newAccount.type === 'apikey' || newAccount.type === 'bedrock') {
        const quotaVal = extra?.quota_limit as number | undefined
        editQuotaLimit.value = quotaVal && quotaVal > 0 ? quotaVal : null
        const dailyVal = extra?.quota_daily_limit as number | undefined
        editQuotaDailyLimit.value = dailyVal && dailyVal > 0 ? dailyVal : null
        const weeklyVal = extra?.quota_weekly_limit as number | undefined
        editQuotaWeeklyLimit.value = weeklyVal && weeklyVal > 0 ? weeklyVal : null
        // Load quota reset mode config
        editDailyResetMode.value = (extra?.quota_daily_reset_mode as 'rolling' | 'fixed') || null
        editDailyResetHour.value = (extra?.quota_daily_reset_hour as number) ?? null
        editWeeklyResetMode.value = (extra?.quota_weekly_reset_mode as 'rolling' | 'fixed') || null
        editWeeklyResetDay.value = (extra?.quota_weekly_reset_day as number) ?? null
        editWeeklyResetHour.value = (extra?.quota_weekly_reset_hour as number) ?? null
        editResetTimezone.value = (extra?.quota_reset_timezone as string) || null
        // Load quota notify config
        loadQuotaNotifyFromExtra(extra)
      } else {
        editQuotaLimit.value = null
        editQuotaDailyLimit.value = null
        editQuotaWeeklyLimit.value = null
        editDailyResetMode.value = null
        editDailyResetHour.value = null
        editWeeklyResetMode.value = null
        editWeeklyResetDay.value = null
        editWeeklyResetHour.value = null
        editResetTimezone.value = null
        resetQuotaNotify()
      }

      // Load quota control settings (Anthropic OAuth/SetupToken only)
      loadQuotaControlSettings(newAccount)

      loadTempUnschedRules(credentials)
      loadAccountSchedulingThresholdOverride(newAccount.platform, credentials)

      // Load header override state (OpenAI API key)
      headerOverrideEnabled.value = false
      headerOverrideRows.value = []
      if (newAccount.credentials && isHeaderOverrideCapable(newAccount.platform, newAccount.type)) {
        const overrideCreds = newAccount.credentials as Record<string, unknown>
        headerOverrideEnabled.value = overrideCreds[HEADER_OVERRIDE_ENABLED_CREDENTIAL_KEY] === true
        headerOverrideRows.value = splitHeaderOverridesObject(overrideCreds[HEADER_OVERRIDES_CREDENTIAL_KEY])
      }

      // Initialize API Key fields for apikey type
      if (newAccount.type === 'apikey' && newAccount.credentials) {
        const credentials = newAccount.credentials as Record<string, unknown>
        openCodeSettings.value = readOpenCodeSettings(credentials)
        // 国产供应商：读取 account_mode 与 api_protocol 作为可编辑初始值
        // （编辑弹窗允许修正两者，用于修复早期存错默认值的账号）。
        if (isCNProviderPlatform(newAccount.platform)) {
          editAccountMode.value = credentials.account_mode === 'coding' ? 'coding' : 'payg'
          const storedProtocol = credentials.api_protocol
          editApiProtocol.value =
            storedProtocol === 'anthropic' || storedProtocol === 'responses'
              ? storedProtocol
              : 'chat_completions'
          if (!cnSupportsNativeResponses(newAccount.platform) && editApiProtocol.value === 'responses') {
            editApiProtocol.value = 'chat_completions'
          }
          if (newAccount.platform === 'zhipu') {
            editZhipuOrganization.value =
              typeof credentials.zhipu_organization === 'string' ? credentials.zhipu_organization : ''
            editZhipuProject.value =
              typeof credentials.zhipu_project === 'string' ? credentials.zhipu_project : ''
          }
        }
        const platformDefaultUrl = defaultBaseUrl.value
        editBaseUrl.value =
          (credentials.base_url as string) ||
          (newAccount.platform === 'opencode_go'
            ? openCodeBaseUrl(openCodeSettings.value.account_mode)
            : platformDefaultUrl)

        // Load model mappings and detect mode
        loadModelRestrictionFromMapping(
          credentials.model_mapping as Record<string, unknown> | undefined,
          credentials.model_reasoning_efforts as Record<string, unknown> | undefined,
        )

        // Load pool mode
        poolModeEnabled.value = credentials.pool_mode === true
        poolModeRetryCount.value = normalizePoolModeRetryCount(
          Number(credentials.pool_mode_retry_count ?? DEFAULT_POOL_MODE_RETRY_COUNT),
        )
        poolModeRetryStatusCodesInput.value = formatPoolModeRetryStatusCodes(
          credentials.pool_mode_retry_status_codes,
        )

        // Load custom error codes
        customErrorCodesEnabled.value = credentials.custom_error_codes_enabled === true
        const existingErrorCodes = credentials.custom_error_codes as number[] | undefined
        if (existingErrorCodes && Array.isArray(existingErrorCodes)) {
          selectedErrorCodes.value = [...existingErrorCodes]
        } else {
          selectedErrorCodes.value = []
        }
      } else if (newAccount.type === 'bedrock' && newAccount.credentials) {
        const bedrockCreds = newAccount.credentials as Record<string, unknown>
        const authMode = (bedrockCreds.auth_mode as string) || 'sigv4'
        editBedrockRegion.value = (bedrockCreds.aws_region as string) || ''
        editBedrockForceGlobal.value = (bedrockCreds.aws_force_global as string) === 'true'

        if (authMode === 'apikey') {
          editBedrockApiKeyValue.value = ''
        } else {
          editBedrockAccessKeyId.value = (bedrockCreds.aws_access_key_id as string) || ''
          editBedrockSecretAccessKey.value = ''
          editBedrockSessionToken.value = ''
        }

        // Load pool mode for bedrock
        poolModeEnabled.value = bedrockCreds.pool_mode === true
        const retryCount = bedrockCreds.pool_mode_retry_count
        poolModeRetryCount.value =
          typeof retryCount === 'number' && retryCount >= 0 ? retryCount : DEFAULT_POOL_MODE_RETRY_COUNT
        poolModeRetryStatusCodesInput.value = formatPoolModeRetryStatusCodes(
          bedrockCreds.pool_mode_retry_status_codes,
        )

        // Load quota limits for bedrock
        const bedrockExtra = (newAccount.extra as Record<string, unknown>) || {}
        editQuotaLimit.value = typeof bedrockExtra.quota_limit === 'number' ? bedrockExtra.quota_limit : null
        editQuotaDailyLimit.value =
          typeof bedrockExtra.quota_daily_limit === 'number' ? bedrockExtra.quota_daily_limit : null
        editQuotaWeeklyLimit.value =
          typeof bedrockExtra.quota_weekly_limit === 'number' ? bedrockExtra.quota_weekly_limit : null
        // Load quota notify for bedrock
        loadQuotaNotifyFromExtra(bedrockExtra)

        // Load model mappings for bedrock
        loadModelRestrictionFromMapping(bedrockCreds.model_mapping as Record<string, unknown> | undefined)
      } else if (newAccount.type === 'upstream' && newAccount.credentials) {
        const credentials = newAccount.credentials as Record<string, unknown>
        editBaseUrl.value = (credentials.base_url as string) || ''
      } else if (
        (newAccount.platform === 'anthropic' || newAccount.platform === 'gemini') &&
        newAccount.type === 'service_account' &&
        newAccount.credentials
      ) {
        const credentials = newAccount.credentials as Record<string, unknown>
        editVertexProjectId.value = (credentials.project_id as string) || ''
        editVertexClientEmail.value = (credentials.client_email as string) || ''
        editVertexLocation.value =
          (credentials.location as string) || (credentials.vertex_location as string) || 'us-central1'

        // Load model mappings for service_account
        loadModelRestrictionFromMapping(credentials.model_mapping as Record<string, unknown> | undefined)
      } else {
        const platformDefaultUrl = defaultBaseUrl.value
        editBaseUrl.value = platformDefaultUrl

        // Load model mappings for OpenAI OAuth accounts
        if (newAccount.platform === 'openai' && newAccount.credentials) {
          const oauthCredentials = newAccount.credentials as Record<string, unknown>
          loadModelRestrictionFromMapping(
            oauthCredentials.model_mapping as Record<string, unknown> | undefined,
            newAccount.platform === 'openai'
              ? (oauthCredentials.model_reasoning_efforts as Record<string, unknown> | undefined)
              : undefined,
          )
        } else {
          modelRestrictionMode.value = 'whitelist'
          modelMappings.value = []
          allowedModels.value = []
        }
        poolModeEnabled.value = false
        poolModeRetryCount.value = DEFAULT_POOL_MODE_RETRY_COUNT
        poolModeRetryStatusCodesInput.value = ''
        customErrorCodesEnabled.value = false
        selectedErrorCodes.value = []
      }
      editApiKey.value = ''
    }

    async function loadTLSProfiles() {
      try {
        const profiles = await adminAPI.tlsFingerprintProfiles.list()
        tlsFingerprintProfiles.value = profiles.map((p) => ({ id: p.id, name: p.name }))
      } catch {
        tlsFingerprintProfiles.value = []
      }
    }

    watch(
      [() => props.show, () => props.account],
      ([show, newAccount], [wasShow, previousAccount]) => {
        if (!show) loginCredentials.value = {}
        if (!show || newAccount?.platform !== 'openai') {
          return
        }
        if (!wasShow) {
          loadGlobalFeatureStates()
        }
        if (!wasShow || newAccount !== previousAccount) {
          protectionAccount.value = newAccount
          syncFormFromAccount(newAccount)
          loadTLSProfiles()
        }
      },
      { immediate: true },
    )

    // Model mapping helpers
    const addModelMapping = () => {
      modelMappings.value.push({ from: '', to: '' })
    }

    const removeModelMapping = (index: number) => {
      modelMappings.value.splice(index, 1)
    }

    const addPresetMapping = (from: string, to: string) => {
      const exists = modelMappings.value.some((m) => m.from === from)
      if (exists) {
        appStore.showInfo(t('admin.accounts.mappingExists', { model: from }))
        return
      }
      modelMappings.value.push({ from, to })
    }

    const addOpenAICompactModelMapping = () => {
      openAICompactModelMappings.value.push({ from: '', to: '' })
    }

    const removeOpenAICompactModelMapping = (index: number) => {
      openAICompactModelMappings.value.splice(index, 1)
    }

    // Error code toggle helper
    const toggleErrorCode = (code: number) => {
      const index = selectedErrorCodes.value.indexOf(code)
      if (index === -1) {
        // Adding code - check for 429/529 warning
        if (code === 429) {
          if (!confirm(t('admin.accounts.customErrorCodes429Warning'))) {
            return
          }
        } else if (code === 529) {
          if (!confirm(t('admin.accounts.customErrorCodes529Warning'))) {
            return
          }
        }
        selectedErrorCodes.value.push(code)
      } else {
        selectedErrorCodes.value.splice(index, 1)
      }
    }

    // Add custom error code from input
    const addCustomErrorCode = () => {
      const code = customErrorCodeInput.value
      if (code === null || code < 100 || code > 599) {
        appStore.showError(t('admin.accounts.invalidErrorCode'))
        return
      }
      if (selectedErrorCodes.value.includes(code)) {
        appStore.showInfo(t('admin.accounts.errorCodeExists'))
        return
      }
      // Check for 429/529 warning
      if (code === 429) {
        if (!confirm(t('admin.accounts.customErrorCodes429Warning'))) {
          return
        }
      } else if (code === 529) {
        if (!confirm(t('admin.accounts.customErrorCodes529Warning'))) {
          return
        }
      }
      selectedErrorCodes.value.push(code)
      customErrorCodeInput.value = null
    }

    // Remove error code
    const removeErrorCode = (code: number) => {
      const index = selectedErrorCodes.value.indexOf(code)
      if (index !== -1) {
        selectedErrorCodes.value.splice(index, 1)
      }
    }

    const addTempUnschedRule = (preset?: TempUnschedRuleForm) => {
      if (preset) {
        tempUnschedRules.value.push({ scope: '', ...preset })
        return
      }
      tempUnschedRules.value.push({
        scope: '',
        error_code: null,
        keywords: '',
        duration_minutes: 30,
        description: '',
      })
    }

    const removeTempUnschedRule = (index: number) => {
      tempUnschedRules.value.splice(index, 1)
    }

    const moveTempUnschedRule = (index: number, direction: number) => {
      const target = index + direction
      if (target < 0 || target >= tempUnschedRules.value.length) return
      const rules = tempUnschedRules.value
      const current = rules[index]
      rules[index] = rules[target]
      rules[target] = current
    }

    const buildTempUnschedRules = (rules: TempUnschedRuleForm[]) => {
      const out: Array<{
        error_code: number
        keywords: string[]
        duration_minutes: number
        description: string
        scope?: '' | 'account' | 'model'
      }> = []

      for (const rule of rules) {
        const errorCode = Number(rule.error_code)
        const duration = Number(rule.duration_minutes)
        const keywords = splitTempUnschedKeywords(rule.keywords)
        if (!Number.isFinite(errorCode) || errorCode < 100 || errorCode > 599) {
          continue
        }
        if (!Number.isFinite(duration) || duration <= 0) {
          continue
        }
        if (keywords.length === 0) {
          continue
        }
        out.push({
          error_code: Math.trunc(errorCode),
          keywords,
          duration_minutes: Math.trunc(duration),
          description: rule.description.trim(),
          scope: rule.scope || undefined,
        })
      }

      return out
    }

    const applyTempUnschedConfig = (credentials: Record<string, unknown>) => {
      if (!tempUnschedEnabled.value) {
        delete credentials.temp_unschedulable_enabled
        delete credentials.temp_unschedulable_rules
        return true
      }

      const rules = buildTempUnschedRules(tempUnschedRules.value)
      if (rules.length === 0) {
        appStore.showError(t('admin.accounts.tempUnschedulable.rulesInvalid'))
        return false
      }

      credentials.temp_unschedulable_enabled = true
      credentials.temp_unschedulable_rules = rules
      return true
    }

    function supportsAccountSchedulingThresholdOverridePlatform(platform: Account['platform'] | undefined) {
      return platform === 'openai'
    }

    function normalizeAccountSchedulingThresholdOverride(value: unknown): number | null {
      if (value === null || value === undefined || value === '') {
        return null
      }
      const numeric = Number(value)
      if (!Number.isFinite(numeric)) {
        return null
      }
      const integer = Math.trunc(numeric)
      if (integer < 1 || integer > 100) {
        return null
      }
      return integer
    }

    function clampAccountSchedulingThresholdOverride(value: unknown): number {
      return Math.min(100, Math.max(1, Math.trunc(Number(value) || 100)))
    }

    function loadAccountSchedulingThresholdOverride(
      platform: Account['platform'] | undefined,
      credentials: Record<string, unknown> | undefined,
    ) {
      if (!supportsAccountSchedulingThresholdOverridePlatform(platform)) {
        accountSchedulingThresholdOverrideEnabled.value = false
        accountSchedulingThresholdOverrideValue.value = 100
        return
      }
      const value = normalizeAccountSchedulingThresholdOverride(
        credentials?.[ACCOUNT_SCHEDULING_THRESHOLD_CREDENTIAL_KEY],
      )
      accountSchedulingThresholdOverrideEnabled.value = value !== null
      accountSchedulingThresholdOverrideValue.value = value ?? 100
    }

    const applyAccountSchedulingThresholdOverridePatch = (
      credentials: Record<string, unknown>,
      currentCredentials: Record<string, unknown>,
      platform: Account['platform'] | undefined = props.account?.platform,
    ) => {
      if (!supportsAccountSchedulingThresholdOverridePlatform(platform)) {
        return
      }
      const current = normalizeAccountSchedulingThresholdOverride(
        currentCredentials[ACCOUNT_SCHEDULING_THRESHOLD_CREDENTIAL_KEY],
      )
      if (!accountSchedulingThresholdOverrideEnabled.value) {
        if (current !== null) {
          credentials[ACCOUNT_SCHEDULING_THRESHOLD_CREDENTIAL_KEY] = null
        }
        return
      }
      const next = clampAccountSchedulingThresholdOverride(accountSchedulingThresholdOverrideValue.value)
      if (current !== next) {
        credentials[ACCOUNT_SCHEDULING_THRESHOLD_CREDENTIAL_KEY] = next
      }
    }

    function loadTempUnschedRules(credentials?: Record<string, unknown>) {
      tempUnschedEnabled.value = credentials?.temp_unschedulable_enabled === true
      const rawRules = credentials?.temp_unschedulable_rules
      if (!Array.isArray(rawRules)) {
        tempUnschedRules.value = []
        return
      }

      tempUnschedRules.value = rawRules.map((rule) => {
        const entry = rule as Record<string, unknown>
        return {
          error_code: toPositiveNumber(entry.error_code),
          keywords: formatTempUnschedKeywords(entry.keywords),
          duration_minutes: toPositiveNumber(entry.duration_minutes),
          description: typeof entry.description === 'string' ? entry.description : '',
          scope: entry.scope === 'account' || entry.scope === 'model' ? entry.scope : '',
        }
      })
    }

    // Load quota control settings from account (Anthropic OAuth/SetupToken only)
    function loadQuotaControlSettings(account: Account) {
      // Reset all quota control state first
      windowCostEnabled.value = false
      windowCostLimit.value = null
      windowCostStickyReserve.value = null
      sessionLimitEnabled.value = false
      maxSessions.value = null
      sessionIdleTimeout.value = null
      rpmLimitEnabled.value = false
      baseRpm.value = null
      rpmStrategy.value = 'tiered'
      rpmStickyBuffer.value = null
      userMsgQueueMode.value = ''
      tlsFingerprintEnabled.value = false
      tlsFingerprintProfileId.value = null
      sessionIdMaskingEnabled.value = false
      cacheTTLOverrideEnabled.value = false
      cacheTTLOverrideTarget.value = '5m'
      customBaseUrlEnabled.value = false
      customBaseUrl.value = ''

      // Remaining quota control settings only apply to Anthropic accounts
      if (account.platform !== 'anthropic') {
        return
      }

      // Window cost / session limit only apply to Anthropic OAuth/SetupToken accounts
      if (account.type !== 'oauth' && account.type !== 'setup-token') {
        return
      }

      // Load from extra field (via backend DTO fields)
      if (account.window_cost_limit != null && account.window_cost_limit > 0) {
        windowCostEnabled.value = true
        windowCostLimit.value = account.window_cost_limit
        windowCostStickyReserve.value = account.window_cost_sticky_reserve ?? 10
      }

      if (account.max_sessions != null && account.max_sessions > 0) {
        sessionLimitEnabled.value = true
        maxSessions.value = account.max_sessions
        sessionIdleTimeout.value = account.session_idle_timeout_minutes ?? 5
      }

      // RPM limit
      if (account.base_rpm != null && account.base_rpm > 0) {
        rpmLimitEnabled.value = true
        baseRpm.value = account.base_rpm
        rpmStrategy.value = (account.rpm_strategy as 'tiered' | 'sticky_exempt') || 'tiered'
        rpmStickyBuffer.value = account.rpm_sticky_buffer ?? null
      }

      // UMQ mode（独立于 RPM 加载，防止编辑无 RPM 账号时丢失已有配置）
      userMsgQueueMode.value = account.user_msg_queue_mode ?? ''

      // Load TLS fingerprint setting
      if (account.enable_tls_fingerprint === true) {
        tlsFingerprintEnabled.value = true
      }
      tlsFingerprintProfileId.value = account.tls_fingerprint_profile_id ?? null

      // Load session ID masking setting
      if (account.session_id_masking_enabled === true) {
        sessionIdMaskingEnabled.value = true
      }

      // Load cache TTL override setting
      if (account.cache_ttl_override_enabled === true) {
        cacheTTLOverrideEnabled.value = true
        cacheTTLOverrideTarget.value = account.cache_ttl_override_target || '5m'
      }

      // Load custom base URL setting
      if (account.custom_base_url_enabled === true) {
        customBaseUrlEnabled.value = true
        customBaseUrl.value = account.custom_base_url || ''
      }
    }

    function formatTempUnschedKeywords(value: unknown) {
      if (Array.isArray(value)) {
        return value
          .filter((item): item is string => typeof item === 'string')
          .map((item) => item.trim())
          .filter((item) => item.length > 0)
          .join(', ')
      }
      if (typeof value === 'string') {
        return value
      }
      return ''
    }

    const splitTempUnschedKeywords = (value: string) => {
      return value
        .split(/[,;]/)
        .map((item) => item.trim())
        .filter((item) => item.length > 0)
    }

    function toPositiveNumber(value: unknown) {
      const num = Number(value)
      if (!Number.isFinite(num) || num <= 0) {
        return null
      }
      return Math.trunc(num)
    }

    const formatDateTimeLocal = formatDateTimeLocalInput
    const parseDateTimeLocal = parseDateTimeLocalInput

    // Methods
    const handleClose = () => {
      loginCredentials.value = {}
      emit('close')
    }

    const submitUpdateAccount = async (accountID: string, updatePayload: Record<string, unknown>) => {
      if (props.account?.platform !== 'openai' || props.account.id !== accountID) return
      submitting.value = true
      try {
        if (!isSparkShadow.value && Object.keys(loginCredentials.value).length) {
          if (loginCredentials.value.login_totp_secret?.trim()) {
            try {
              parseAccountTotp(loginCredentials.value.login_totp_secret)
            } catch {
              throw new Error(t('admin.accounts.loginInfo.invalidSecret'))
            }
          }
          updatePayload.credentials = {
            ...((updatePayload.credentials as Record<string, unknown>) || props.account?.credentials || {}),
            ...loginCredentials.value,
          }
        }
        const updatedAccount = await adminAPI.accounts.update(accountID, updatePayload)
        appStore.showSuccess(t('admin.accounts.accountUpdated'))
        emit('updated', updatedAccount)
        handleClose()
      } catch (error: any) {
        appStore.showError(error.message || t('admin.accounts.failedToUpdate'))
      } finally {
        submitting.value = false
      }
    }

    const handleSubmit = async () => {
      if (protectionBusy.value) return
      if (props.account?.platform !== 'openai') return
      const accountID = props.account.id

      if (form.status !== 'active' && form.status !== 'inactive' && form.status !== 'error') {
        appStore.showError(t('admin.accounts.pleaseSelectStatus'))
        return
      }

      const updatePayload: Record<string, unknown> = { ...form }
      try {
        // JSON null 表示清除代理：后端用字段是否出现区分“未改”和“清空”。
        updatePayload.proxy_id = form.proxy_id ?? null
        if (form.expires_at === null) {
          updatePayload.expires_at = 0
        }
        // load_factor: 空值/NaN/0/负数 时发送 0（后端约定 <= 0 = 清除）
        const lf = form.load_factor
        if (lf == null || Number.isNaN(lf) || lf <= 0) {
          updatePayload.load_factor = 0
        }
        updatePayload.auto_pause_on_expired = autoPauseOnExpired.value
        if (props.account.type === 'apikey') {
          updatePayload.upstream_billing_probe_enabled = upstreamBillingAutoProbeEnabled.value
          updatePayload.upstream_billing_rate_sync_enabled = upstreamBillingRateSyncEnabled.value
          if (upstreamBillingRateSyncEnabled.value) {
            delete updatePayload.rate_multiplier
          }
        }

        // For apikey type, handle credentials update
        if (props.account.type === 'apikey') {
          const currentCredentials = (props.account.credentials as Record<string, unknown>) || {}
          const newBaseUrl = editBaseUrl.value.trim() || defaultBaseUrl.value
          const shouldApplyModelMapping = !(
            props.account.platform === 'openai' && openaiPassthroughEnabled.value
          )

          // Always update credentials for apikey type to handle model mapping changes
          const newCredentials: Record<string, unknown> = {
            ...currentCredentials,
            base_url: newBaseUrl,
          }
          // Handle API key
          // 后端响应已脱敏：currentCredentials 不会再包含 api_key 原文。
          // 用户填入新值则覆盖；留空时优先看 credentials_status.has_api_key；
          // 若后端尚未升级（无 credentials_status），回退读旧结构 currentCredentials.api_key。
          // 两者都无才报错。
          const hasExistingApiKey =
            props.account.credentials_status?.has_api_key ?? Boolean(currentCredentials.api_key)
          if (editApiKey.value.trim()) {
            newCredentials.api_key = editApiKey.value.trim()
          } else if (!hasExistingApiKey) {
            appStore.showError(t('admin.accounts.apiKeyIsRequired'))
            return
          }

          // Add model mapping if configured（OpenAI 开启自动透传时保留现有映射，不再编辑）
          if (shouldApplyModelMapping) {
            newCredentials.model_mapping = buildModelRestrictionMapping() ?? {}
          } else if (currentCredentials.model_mapping) {
            newCredentials.model_mapping = currentCredentials.model_mapping
          }
          if (props.account.platform === 'openai') {
            if (shouldApplyModelMapping) {
              applyOpenAIModelReasoningEffortCredentials(newCredentials)
            }
            applyOpenAIEndpointCapabilities(newCredentials)
            const compactModelMapping = buildModelMappingObject(
              'mapping',
              [],
              openAICompactModelMappings.value,
            )
            if (compactModelMapping) {
              newCredentials.compact_model_mapping = compactModelMapping
            } else {
              delete newCredentials.compact_model_mapping
            }
          }

          // Add pool mode if enabled
          if (poolModeEnabled.value) {
            newCredentials.pool_mode = true
            newCredentials.pool_mode_retry_count = normalizePoolModeRetryCount(poolModeRetryCount.value)
            const parsedRetryStatusCodes = parsePoolModeRetryStatusCodes(poolModeRetryStatusCodesInput.value)
            if (parsedRetryStatusCodes.length > 0) {
              newCredentials.pool_mode_retry_status_codes = parsedRetryStatusCodes
            } else {
              delete newCredentials.pool_mode_retry_status_codes
            }
          } else {
            delete newCredentials.pool_mode
            delete newCredentials.pool_mode_retry_count
            delete newCredentials.pool_mode_retry_status_codes
          }

          // Add custom error codes if enabled
          if (customErrorCodesEnabled.value) {
            newCredentials.custom_error_codes_enabled = true
            newCredentials.custom_error_codes = [...selectedErrorCodes.value]
          } else {
            delete newCredentials.custom_error_codes_enabled
            delete newCredentials.custom_error_codes
          }

          // Add header override if enabled (OpenAI API key)
          if (isHeaderOverrideCapable(props.account.platform, 'apikey')) {
            if (headerOverrideEnabled.value) {
              const headerError = validateHeaderOverrideRows(headerOverrideRows.value)
              if (headerError) {
                appStore.showError(t(`admin.accounts.headerOverride.${headerError}`))
                return
              }
            }
            applyHeaderOverride(newCredentials, headerOverrideEnabled.value, headerOverrideRows.value, 'edit')
          }

          // Add intercept warmup requests setting
          applyInterceptWarmup(newCredentials, interceptWarmupRequests.value, 'edit')
          applyAccountSchedulingThresholdOverridePatch(newCredentials, currentCredentials)
          if (!applyTempUnschedConfig(newCredentials)) {
            return
          }

          updatePayload.credentials = newCredentials
        } else if (props.account.type === 'upstream') {
          const currentCredentials = (props.account.credentials as Record<string, unknown>) || {}
          const newCredentials: Record<string, unknown> = { ...currentCredentials }

          newCredentials.base_url = editBaseUrl.value.trim()

          if (editApiKey.value.trim()) {
            newCredentials.api_key = editApiKey.value.trim()
          }

          // Add intercept warmup requests setting
          applyInterceptWarmup(newCredentials, interceptWarmupRequests.value, 'edit')

          applyAccountSchedulingThresholdOverridePatch(newCredentials, currentCredentials)
          if (!applyTempUnschedConfig(newCredentials)) {
            return
          }

          updatePayload.credentials = newCredentials
        } else {
          // For oauth/setup-token types, only update intercept_warmup_requests if changed
          const currentCredentials = (props.account.credentials as Record<string, unknown>) || {}
          const newCredentials: Record<string, unknown> = { ...currentCredentials }

          applyInterceptWarmup(newCredentials, interceptWarmupRequests.value, 'edit')
          applyAccountSchedulingThresholdOverridePatch(newCredentials, currentCredentials)
          if (!applyTempUnschedConfig(newCredentials)) {
            return
          }

          // The update API treats an empty credentials object as a no-op.
          if (!Object.keys(newCredentials).length) {
            if (currentCredentials.temp_unschedulable_enabled === true) {
              newCredentials.temp_unschedulable_enabled = false
            } else if (currentCredentials.intercept_warmup_requests === true) {
              newCredentials.intercept_warmup_requests = false
            }
          }
          updatePayload.credentials = newCredentials
        }

        // OpenAI OAuth: persist model mapping to credentials
        if (props.account.platform === 'openai' && props.account.type === 'oauth') {
          const currentCredentials = isSparkShadow.value
            ? {}
            : (updatePayload.credentials as Record<string, unknown>) ||
              (props.account.credentials as Record<string, unknown>) ||
              {}
          const newCredentials: Record<string, unknown> = { ...currentCredentials }
          if (props.account.platform === 'openai') {
            applyOpenAIModelMappingCredentials(newCredentials)
          } else {
            newCredentials.model_mapping = buildModelRestrictionMapping() ?? {}
            delete newCredentials.model_reasoning_efforts
          }

          updatePayload.credentials = newCredentials
        }

        // OpenAI: 手动覆盖订阅档位 plan_type（Plus/Pro/Free）。仅 OAuth 非影子账号：
        // 影子账号凭据由母账号管理(且后端会 sanitize),setup-token 无订阅调度语义。
        if (props.account.platform === 'openai' && props.account.type === 'oauth' && !isSparkShadow.value) {
          const currentCredentials =
            (updatePayload.credentials as Record<string, unknown>) ||
            (props.account.credentials as Record<string, unknown>) ||
            {}
          updatePayload.credentials = applyPlanType({ ...currentCredentials }, editPlanType.value)
        }

        // For OpenAI OAuth/SetupToken/API Key accounts, handle passthrough mode in extra
        if (
          props.account.platform === 'openai' &&
          (props.account.type === 'oauth' ||
            props.account.type === 'setup-token' ||
            props.account.type === 'apikey')
        ) {
          const currentExtra =
            ((protectionAccount.value || props.account).extra as Record<string, unknown>) || {}
          const newExtra: Record<string, unknown> = { ...currentExtra }
          if (strictMode.value) {
            newExtra.request_integrity_mode = 'enforce'
          } else if (currentExtra.request_integrity_mode === 'enforce') {
            newExtra.request_integrity_mode = 'off'
          }
          const hadCodexCLIOnlyEnabled = currentExtra.codex_cli_only === true
          if (props.account.type === 'oauth' || props.account.type === 'setup-token') {
            newExtra.openai_oauth_responses_websockets_v2_mode = openaiOAuthResponsesWebSocketV2Mode.value
            newExtra.openai_oauth_responses_websockets_v2_enabled = isOpenAIWSModeEnabled(
              openaiOAuthResponsesWebSocketV2Mode.value,
            )
          } else if (props.account.type === 'apikey') {
            newExtra.openai_apikey_responses_websockets_v2_mode = openaiAPIKeyResponsesWebSocketV2Mode.value
            newExtra.openai_apikey_responses_websockets_v2_enabled = isOpenAIWSModeEnabled(
              openaiAPIKeyResponsesWebSocketV2Mode.value,
            )
          }
          delete newExtra.responses_websockets_v2_enabled
          delete newExtra.openai_ws_enabled
          if (openaiPassthroughEnabled.value) {
            newExtra.openai_passthrough = true
          } else {
            delete newExtra.openai_passthrough
            delete newExtra.openai_oauth_passthrough
          }
          // 缺省即保留 namespace，不写空值，避免 extra 里堆积默认项
          if (props.account.type === 'oauth' && openaiFlattenNamespacesEnabled.value) {
            newExtra.openai_responses_flatten_namespaces = true
          } else {
            delete newExtra.openai_responses_flatten_namespaces
          }
          if (isSparkShadow.value) {
            delete newExtra.openai_long_context_billing_enabled
          } else {
            if (props.account.type === 'oauth') Object.assign(newExtra, resetCreditExtra(resetOptions.value))
            if (props.account.type === 'apikey')
              newExtra[tierKey] = isCustomOpenAIBaseUrl(editBaseUrl.value) && ignoreDefaultTier.value
            newExtra.openai_long_context_billing_enabled = openAILongContextBillingEnabled.value
          }
          if (openAICompactMode.value === 'auto') {
            delete newExtra.openai_compact_mode
          } else {
            newExtra.openai_compact_mode = openAICompactMode.value
          }
          if (props.account.type === 'apikey') {
            if (!openAITextGenerationCapabilityEnabled.value || openAIResponsesMode.value === 'auto') {
              delete newExtra.openai_responses_mode
            } else {
              newExtra.openai_responses_mode = openAIResponsesMode.value
            }
            if (openAIImagesUrlToB64JsonEnabled.value) {
              newExtra.images_url_to_b64_json = true
            } else {
              delete newExtra.images_url_to_b64_json
            }
          }
          applyOpenAIImageSizeTiersToExtra(newExtra, openAIImageSizeTiers.value)
          if (autoPause5hThreshold.value != null && autoPause5hThreshold.value > 0) {
            newExtra.auto_pause_5h_threshold = autoPause5hThreshold.value / 100
          } else {
            delete newExtra.auto_pause_5h_threshold
          }
          if (autoPause7dThreshold.value != null && autoPause7dThreshold.value > 0) {
            newExtra.auto_pause_7d_threshold = autoPause7dThreshold.value / 100
          } else {
            delete newExtra.auto_pause_7d_threshold
          }
          if (autoPause5hDisabled.value) {
            newExtra.auto_pause_5h_disabled = true
          } else {
            delete newExtra.auto_pause_5h_disabled
          }
          if (autoPause7dDisabled.value) {
            newExtra.auto_pause_7d_disabled = true
          } else {
            delete newExtra.auto_pause_7d_disabled
          }

          delete newExtra.codex_image_generation_bridge_enabled
          switch (codexImageToolMode.value) {
            case 'enabled':
            case 'disabled':
              newExtra.codex_image_generation_bridge = codexImageToolMode.value === 'enabled'
              delete newExtra.codex_image_generation_explicit_tool_policy
              break
            case 'block':
              newExtra.codex_image_generation_explicit_tool_policy = 'strip'
              delete newExtra.codex_image_generation_bridge
              break
            default:
              delete newExtra.codex_image_generation_bridge
              delete newExtra.codex_image_generation_explicit_tool_policy
          }

          if (props.account.type === 'oauth' || props.account.type === 'setup-token') {
            if (codexCLIOnlyEnabled.value) {
              newExtra.codex_cli_only = true
            } else if (hadCodexCLIOnlyEnabled) {
              // 关闭时显式写 false，避免 extra 为空被后端忽略导致旧值无法清除
              newExtra.codex_cli_only = false
            } else {
              delete newExtra.codex_cli_only
            }
            // Claude Code 插件放行已迁移到全局 codex_cli_only_whitelist，编辑时清理废弃账号级快捷字段。
            delete newExtra.codex_cli_only_allowed_clients
            if (codexCLIOnlyEnabled.value && codexCLIOnlyAppServerEnabled.value) {
              newExtra.codex_cli_only_allow_app_server = true
            } else {
              delete newExtra.codex_cli_only_allow_app_server
            }
          }

          // 指纹收敛模式：默认 off（不写入）；device/session/full 是显式 opt-in，
          // 必须落键，否则管理员的选择会被后端当作"未设置"而回落到 off（#5610）。
          if (props.account.type === 'oauth') {
            if (codexFingerprintMode.value !== 'off') {
              newExtra.codex_fingerprint_mode = codexFingerprintMode.value
            } else {
              delete newExtra.codex_fingerprint_mode
            }
          }

          updatePayload.extra = newExtra
        }

        // Persist the optional upstream response-header request ID mapping without
        // dropping extra fields maintained by other account settings.
        {
          const currentExtra =
            (updatePayload.extra as Record<string, unknown>) ||
            ((protectionAccount.value || props.account).extra as Record<string, unknown>) ||
            {}
          const newExtra: Record<string, unknown> = { ...currentExtra }
          const headerName = upstreamRequestIdHeader.value.trim()
          if (headerName) {
            newExtra.upstream_request_id_header = headerName
          } else {
            delete newExtra.upstream_request_id_header
          }
          updatePayload.extra = newExtra
        }

        // For apikey/bedrock accounts, handle quota_limit in extra
        if (props.account.type === 'apikey' || props.account.type === 'bedrock') {
          const currentExtra =
            (updatePayload.extra as Record<string, unknown>) ||
            ((protectionAccount.value || props.account).extra as Record<string, unknown>) ||
            {}
          const newExtra: Record<string, unknown> = { ...currentExtra }
          // 上游倍率自动探测对全部 API-key 平台开放（EasySub2api 上游即可应答），
          // Bedrock 凭证无静态 Key 不参与。
          if (props.account.type === 'apikey') {
            delete newExtra.upstream_billing_probe_enabled
            delete newExtra.upstream_billing_rate_sync_enabled
          }
          // Total quota
          if (editQuotaLimit.value != null && editQuotaLimit.value > 0) {
            newExtra.quota_limit = editQuotaLimit.value
          } else {
            delete newExtra.quota_limit
          }
          // Daily quota
          if (editQuotaDailyLimit.value != null && editQuotaDailyLimit.value > 0) {
            newExtra.quota_daily_limit = editQuotaDailyLimit.value
          } else {
            delete newExtra.quota_daily_limit
            delete newExtra.quota_daily_used
            delete newExtra.quota_daily_start
          }
          // Weekly quota
          if (editQuotaWeeklyLimit.value != null && editQuotaWeeklyLimit.value > 0) {
            newExtra.quota_weekly_limit = editQuotaWeeklyLimit.value
          } else {
            delete newExtra.quota_weekly_limit
            delete newExtra.quota_weekly_used
            delete newExtra.quota_weekly_start
          }
          // Quota reset mode config
          if (editDailyResetMode.value === 'fixed') {
            newExtra.quota_daily_reset_mode = 'fixed'
            newExtra.quota_daily_reset_hour = editDailyResetHour.value ?? 0
          } else {
            delete newExtra.quota_daily_reset_mode
            delete newExtra.quota_daily_reset_hour
          }
          if (editWeeklyResetMode.value === 'fixed') {
            newExtra.quota_weekly_reset_mode = 'fixed'
            newExtra.quota_weekly_reset_day = editWeeklyResetDay.value ?? 1
            newExtra.quota_weekly_reset_hour = editWeeklyResetHour.value ?? 0
          } else {
            delete newExtra.quota_weekly_reset_mode
            delete newExtra.quota_weekly_reset_day
            delete newExtra.quota_weekly_reset_hour
          }
          if (editDailyResetMode.value === 'fixed' || editWeeklyResetMode.value === 'fixed') {
            newExtra.quota_reset_timezone = editResetTimezone.value || 'UTC'
          } else {
            delete newExtra.quota_reset_timezone
          }
          // Quota notify config
          writeQuotaNotifyToExtra(newExtra, 'update')
          updatePayload.extra = newExtra
        }

        await submitUpdateAccount(accountID, updatePayload)
      } catch (error: any) {
        appStore.showError(error.message || t('admin.accounts.failedToUpdate'))
      }
    }

    const $ = ui.bindings({
      t,
      handleClose,
      submitting,
      handleSubmit,
      protectionAccount,
      handleProtectionUpdated,
      protectionBusy,
      form,
      loginCredentials,
      isSparkShadow,
      openCodeSettings,
      editBaseUrl,
      baseUrlHint,
      cnPresetPlatform,
      editAccountMode,
      editApiProtocol,
      onCnPresetSelect,
      isCNApiKeyAccount,
      cnAccountModeOptions,
      cnProtocolOptions,
      cnProtocolDescKey,
      editZhipuOrganization,
      editZhipuProject,
      editApiKey,
      isOpenAIModelRestrictionDisabled,
      modelRestrictionMode,
      allowedModels,
      modelMappings,
      getModelMappingKey,
      removeModelMapping,
      addModelMapping,
      presetMappings,
      addPresetMapping,
      poolModeEnabled,
      MAX_POOL_MODE_RETRY_COUNT,
      poolModeRetryCount,
      DEFAULT_POOL_MODE_RETRY_COUNT,
      DEFAULT_POOL_MODE_RETRY_STATUS_CODES,
      poolModeRetryStatusCodesInput,
      customErrorCodesEnabled,
      commonErrorCodes,
      toggleErrorCode,
      selectedErrorCodes,
      addCustomErrorCode,
      customErrorCodeInput,
      removeErrorCode,
      headerOverrideEnabled,
      headerOverrideRows,
      headerOverrideCapable,
      isVertexAPIKeyMode,
      editVertexProjectId,
      VERTEX_LOCATION_SELECT_OPTIONS,
      editVertexLocation,
      editBedrockAccessKeyId,
      editBedrockSecretAccessKey,
      editBedrockSessionToken,
      isBedrockAPIKeyMode,
      editBedrockApiKeyValue,
      editBedrockRegion,
      editBedrockForceGlobal,
      bedrockPresets,
      tempUnschedEnabled,
      tempUnschedPresets,
      addTempUnschedRule,
      tempUnschedRules,
      getTempUnschedRuleKey,
      moveTempUnschedRule,
      removeTempUnschedRule,
      accountSchedulingThresholdOverrideEnabled,
      accountSchedulingThresholdOverrideValue,
      supportsAccountSchedulingThresholdOverride,
      interceptWarmupRequests,
      upstreamRequestIdHeader,
      upstreamBillingRateSyncEnabled,
      handleUpstreamBillingRateSyncChange,
      expiresAtInput,
      browserTimeZone,
      openAIImageSizeTiers,
      openaiPassthroughEnabled,
      openaiFlattenNamespacesEnabled,
      codexImageToolBadgeClass,
      codexImageToolBadgeLabel,
      codexImageToolOptions,
      codexImageToolMode,
      openAIWSModeConcurrencyHintKey,
      openAIWSModeOptions,
      openaiResponsesWebSocketV2Mode,
      openAIResponsesModeOptions,
      openAITextGenerationCapabilityEnabled,
      openAIResponsesMode,
      openAIResponsesStatusKey,
      openAIEndpointCapabilityOptions,
      openAIEndpointCapabilities,
      toggleOpenAIEndpointCapability,
      openAIImagesUrlToB64JsonEnabled,
      upstreamBillingAutoProbeEnabled,
      handleUpstreamBillingAutoProbeChange,
      anthropicPassthroughEnabled,
      anthropicAPIKeyAuthScheme,
      webSearchEmulationMode,
      webSearchGlobalEnabled,
      editQuotaLimit,
      editQuotaDailyLimit,
      editQuotaWeeklyLimit,
      editDailyResetMode,
      editDailyResetHour,
      editWeeklyResetMode,
      editWeeklyResetDay,
      editWeeklyResetHour,
      editResetTimezone,
      quotaNotifyGlobalEnabled,
      quotaNotifyState,
      resetOptions,
      ignoreDefaultTier,
      isCustomOpenAIBaseUrl,
      openAILongContextBillingEnabled,
      codexCLIOnlyEnabled,
      codexCLIOnlyAppServerEnabled,
      strictMode,
      codexFingerprintModeOptions,
      protectionManaged,
      codexFingerprintMode,
      planTypeOptions,
      editPlanType,
      openAICompactModeOptions,
      openAICompactMode,
      openAICompactStatusKey,
      formatDateTime,
      openAICompactModelMappings,
      getOpenAICompactModelMappingKey,
      removeOpenAICompactModelMapping,
      addOpenAICompactModelMapping,
      autoPauseOnExpired,
      autoPause5hDisabled,
      autoPause5hThreshold,
      autoPause7dDisabled,
      autoPause7dThreshold,
      windowCostEnabled,
      windowCostLimit,
      windowCostStickyReserve,
      sessionLimitEnabled,
      maxSessions,
      sessionIdleTimeout,
      rpmLimitEnabled,
      baseRpm,
      rpmStrategy,
      rpmStickyBuffer,
      umqModeOptions,
      userMsgQueueMode,
      tlsFingerprintEnabled,
      tlsFingerprintProfiles,
      tlsFingerprintProfileId,
      sessionIdMaskingEnabled,
      cacheTTLOverrideEnabled,
      cacheTTLOverrideTarget,
      customBaseUrlEnabled,
      customBaseUrl,
      statusOptions,
      selectableGroups,
      authStore,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show && ctx.props.account?.platform === 'openai',
          title: $.t('admin.accounts.editAccount'),
          width: 'wide',
          onClose: $.handleClose,
          slots: {
            footer: () =>
              ctx.props.account ? (
                <div className="components-account-edit-account-modal__panel-61">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: $.handleClose,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'edit-account-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                        'data-tour': 'account-form-submit',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            loading: $.submitting,
                            loadingText: $.t('admin.accounts.updating'),
                          })}
                        >
                          {ui.text($.t('common.update'))}
                        </LoadingButtonContent>
                      }
                    </button>
                  }
                </div>
              ) : null,
          },
        })}
      >
        {ctx.props.account ? (
          <form
            {...ui.dom({
              id: 'edit-account-form',
              onSubmit: ui.event(['prevent'], $.handleSubmit),
              className: 'components-account-edit-account-modal__form',
            })}
          >
            {
              <AccountProtectionPanel
                {...ui.props({
                  account: $.protectionAccount || ctx.props.account,
                  onUpdated: $.handleProtectionUpdated,
                  onBusy: ($event: any) => {
                    $.protectionBusy = $event
                  },
                })}
              />
            }
            {
              <div>
                {<label className="input-label">{ui.text($.t('common.name'))}</label>}
                {
                  <input
                    {...ui.dom(
                      {
                        type: 'text',
                        required: true,
                        className: 'input',
                        'data-tour': 'edit-account-form-name',
                      },
                      ui.control(
                        'input',
                        'text',
                        $.form.name,
                        ($next: any) => {
                          $.form.name = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
              </div>
            }
            {
              <div>
                {<label className="input-label">{ui.text($.t('admin.accounts.notes'))}</label>}
                {
                  <textarea
                    {...ui.dom(
                      { rows: '3', className: 'input', placeholder: $.t('admin.accounts.notesPlaceholder') },
                      ui.control(
                        'textarea',
                        '',
                        $.form.notes,
                        ($next: any) => {
                          $.form.notes = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
                {<p className="input-hint">{ui.text($.t('admin.accounts.notesHint'))}</p>}
              </div>
            }
            {!$.isSparkShadow ? (
              <AccountLoginFields
                {...ui.props({
                  account: ctx.props.account,
                  active: ctx.props.show,
                  modelValue: $.loginCredentials,
                  onUpdateModelValue: ($next: any) => {
                    $.loginCredentials = $next
                  },
                })}
              />
            ) : null}
            {ctx.props.account.platform === 'opencode_go' ? (
              <OpenCodeAccountFields
                {...ui.props({
                  modelValue: $.openCodeSettings,
                  onUpdateModelValue: ($next: any) => {
                    $.openCodeSettings = $next
                  },
                  baseUrl: $.editBaseUrl,
                  onUpdateBaseUrl: ($next: any) => {
                    $.editBaseUrl = $next
                  },
                })}
              />
            ) : null}
            {ctx.props.account.type === 'apikey' ? (
              <div className="components-account-edit-account-modal__panel">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.baseUrl'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          { type: 'text', className: 'input', placeholder: 'https://api.openai.com' },
                          ui.control(
                            'input',
                            'text',
                            $.editBaseUrl,
                            ($next: any) => {
                              $.editBaseUrl = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {$.baseUrlHint ? <p className="input-hint">{ui.text($.baseUrlHint)}</p> : null}
                    {$.isCNApiKeyAccount ? (
                      <CnBaseUrlPresets
                        {...ui.props({
                          className: 'components-account-edit-account-modal__grok-base-url-presets',
                          platform: $.cnPresetPlatform,
                          mode: $.editAccountMode,
                          protocol: $.editApiProtocol,
                          currentUrl: $.editBaseUrl,
                          onSelect: $.onCnPresetSelect,
                        })}
                      />
                    ) : null}
                  </div>
                }
                {$.isCNApiKeyAccount ? (
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.cnProviders.accountMode.title'))}
                      </label>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-2">
                        {ui.list($.cnAccountModeOptions, (opt) => (
                          <LiquidButton
                            key={opt.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: [
                                'components-account-edit-account-modal__action-12',
                                $.editAccountMode === opt.value
                                  ? 'components-account-edit-account-modal__action-13'
                                  : 'components-account-edit-account-modal__action-14',
                              ],
                              onClick: () => {
                                $.editAccountMode = opt.value
                              },
                            })}
                          >
                            {ui.text($.t(`admin.accounts.cnProviders.accountMode.${opt.labelKey}`))}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t(`admin.accounts.cnProviders.accountMode.${$.editAccountMode}Desc`))}
                      </p>
                    }
                  </div>
                ) : null}
                {$.isCNApiKeyAccount ? (
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.cnProviders.apiProtocol.title'))}
                      </label>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-2">
                        {ui.list($.cnProtocolOptions, (opt) => (
                          <LiquidButton
                            key={opt.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: [
                                'components-account-edit-account-modal__action-12',
                                $.editApiProtocol === opt.value
                                  ? 'components-account-edit-account-modal__action-13'
                                  : 'components-account-edit-account-modal__action-14',
                              ],
                              onClick: () => {
                                $.editApiProtocol = opt.value
                              },
                            })}
                          >
                            {ui.text($.t(`admin.accounts.cnProviders.apiProtocol.${opt.labelKey}`))}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t(`admin.accounts.cnProviders.apiProtocol.${$.cnProtocolDescKey}Desc`))}
                      </p>
                    }
                  </div>
                ) : null}
                {ctx.props.account.platform === 'zhipu' && $.editAccountMode === 'coding' ? (
                  <div className="components-account-edit-account-modal__panel-3">
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.cnProviders.zhipuTeam.organization'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'components-account-edit-account-modal__field input',
                                placeholder: $.t(
                                  'admin.accounts.cnProviders.zhipuTeam.organizationPlaceholder',
                                ),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.editZhipuOrganization,
                                ($next: any) => {
                                  $.editZhipuOrganization = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.cnProviders.zhipuTeam.project'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'components-account-edit-account-modal__field input',
                                placeholder: $.t('admin.accounts.cnProviders.zhipuTeam.projectPlaceholder'),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.editZhipuProject,
                                ($next: any) => {
                                  $.editZhipuProject = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t('admin.accounts.cnProviders.zhipuTeam.hint'))}
                      </p>
                    }
                  </div>
                ) : null}
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.apiKey'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'password',
                            className: 'components-account-edit-account-modal__field input',
                            autoComplete: 'new-password',
                            'data-1p-ignore': true,
                            'data-lpignore': 'true',
                            'data-bwignore': 'true',
                            placeholder: 'sk-proj-...',
                          },
                          ui.control(
                            'input',
                            'password',
                            $.editApiKey,
                            ($next: any) => {
                              $.editApiKey = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.leaveEmptyToKeep'))}</p>}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                    {$.isOpenAIModelRestrictionDisabled ? (
                      <div className="components-account-edit-account-modal__panel-4">
                        {
                          <p className="components-account-edit-account-modal__description">
                            {ui.text($.t('admin.accounts.openai.modelRestrictionDisabledByPassthrough'))}
                          </p>
                        }
                      </div>
                    ) : (
                      <>
                        {
                          <div className="components-account-edit-account-modal__panel-5">
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.modelRestrictionMode = 'whitelist'
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-15',
                                    $.modelRestrictionMode === 'whitelist'
                                      ? 'components-account-edit-account-modal__action-16'
                                      : 'components-account-edit-account-modal__action-17',
                                  ],
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.accounts.modelWhitelist'))}
                              </LiquidButton>
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.modelRestrictionMode = 'mapping'
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-15',
                                    $.modelRestrictionMode === 'mapping'
                                      ? 'components-account-edit-account-modal__action-18'
                                      : 'components-account-edit-account-modal__action-17',
                                  ],
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M8 7h12m0 0l-4-4m4 4l-4 4m0 6H4m0 0l4 4m-4-4l4-4',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.accounts.modelMapping'))}
                              </LiquidButton>
                            }
                          </div>
                        }
                        {$.modelRestrictionMode === 'whitelist' ? (
                          <div>
                            {
                              <ModelWhitelistSelector
                                {...ui.props({
                                  platform: 'openai',
                                  accountId: ctx.props.account.id,
                                  accountType: ctx.props.account.type,
                                  modelValue: $.allowedModels,
                                  onUpdateModelValue: ($next: any) => {
                                    $.allowedModels = $next
                                  },
                                })}
                              />
                            }
                            {
                              <p className="components-account-edit-account-modal__description-2">
                                {ui.text(
                                  $.t('admin.accounts.selectedModels', {
                                    count: $.allowedModels.length,
                                  }),
                                )}{' '}
                                {$.allowedModels.length === 0 && $.modelMappings.length === 0 ? (
                                  <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                                ) : null}
                              </p>
                            }
                          </div>
                        ) : (
                          <div>
                            {
                              <div className="components-account-edit-account-modal__panel-6">
                                {
                                  <p className="components-account-edit-account-modal__description-3">
                                    {
                                      <svg
                                        className="components-account-edit-account-modal__icon-2"
                                        fill="none"
                                        viewBox="0 0 24 24"
                                        stroke="currentColor"
                                      >
                                        {
                                          <path
                                            {...ui.dom({
                                              strokeLinecap: 'round',
                                              strokeLinejoin: 'round',
                                              strokeWidth: '2',
                                              d: 'M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z',
                                            })}
                                          />
                                        }
                                      </svg>
                                    }{' '}
                                    {ui.text($.t('admin.accounts.mapRequestModels'))}
                                  </p>
                                }
                              </div>
                            }
                            {$.modelMappings.length > 0 ? (
                              <div className="components-account-edit-account-modal__panel-7">
                                {ui.list($.modelMappings, (mapping, index) => (
                                  <div
                                    key={$.getModelMappingKey(mapping)}
                                    className="components-account-edit-account-modal__panel-8"
                                  >
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'text',
                                            className: 'components-account-edit-account-modal__field-2 input',
                                            placeholder: $.t('admin.accounts.requestModel'),
                                          },
                                          ui.control(
                                            'input',
                                            'text',
                                            mapping.from,
                                            ($next: any) => {
                                              mapping.from = $next
                                            },
                                            [],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <svg
                                        className="components-account-edit-account-modal__icon-3"
                                        fill="none"
                                        viewBox="0 0 24 24"
                                        stroke="currentColor"
                                      >
                                        {
                                          <path
                                            {...ui.dom({
                                              strokeLinecap: 'round',
                                              strokeLinejoin: 'round',
                                              strokeWidth: '2',
                                              d: 'M14 5l7 7m0 0l-7 7m7-7H3',
                                            })}
                                          />
                                        }
                                      </svg>
                                    }
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'text',
                                            className: 'components-account-edit-account-modal__field-2 input',
                                            placeholder: $.t('admin.accounts.actualModel'),
                                          },
                                          ui.control(
                                            'input',
                                            'text',
                                            mapping.to,
                                            ($next: any) => {
                                              mapping.to = $next
                                            },
                                            [],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          onClick: () => {
                                            $.removeModelMapping(index)
                                          },
                                          className: 'components-account-edit-account-modal__action',
                                        })}
                                      >
                                        {
                                          <svg
                                            className="components-account-edit-account-modal__icon-4"
                                            fill="none"
                                            viewBox="0 0 24 24"
                                            stroke="currentColor"
                                          >
                                            {
                                              <path
                                                {...ui.dom({
                                                  strokeLinecap: 'round',
                                                  strokeLinejoin: 'round',
                                                  strokeWidth: '2',
                                                  d: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
                                                })}
                                              />
                                            }
                                          </svg>
                                        }
                                      </LiquidButton>
                                    }
                                  </div>
                                ))}
                              </div>
                            ) : null}
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: $.addModelMapping,
                                  className: 'components-account-edit-account-modal__action-2',
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon-2"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M12 4v16m8-8H4',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.accounts.addMapping'))}
                              </LiquidButton>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-9">
                                {ui.list($.presetMappings, (preset) => (
                                  <LiquidButton
                                    key={preset.label}
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.addPresetMapping(preset.from, preset.to)
                                      },
                                      className: [
                                        'components-account-edit-account-modal__action-19',
                                        preset.color,
                                      ],
                                    })}
                                  >
                                    {' + '}
                                    {ui.text(preset.label)}
                                  </LiquidButton>
                                ))}
                              </div>
                            }
                          </div>
                        )}
                      </>
                    )}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.poolMode'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.poolModeHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.poolModeEnabled = !$.poolModeEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.poolModeEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.poolModeEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-11">
                        {
                          <p className="components-account-edit-account-modal__description-5">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationCircle',
                                  size: 'sm',
                                  className: 'components-account-edit-account-modal__icon-5',
                                  strokeWidth: 2,
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.poolModeInfo'))}
                          </p>
                        }
                      </div>
                    ) : null}
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.poolModeRetryCount'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'number',
                                min: '0',
                                max: $.MAX_POOL_MODE_RETRY_COUNT,
                                step: '1',
                                className: 'input',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.poolModeRetryCount,
                                ($next: any) => {
                                  $.poolModeRetryCount = $next
                                },
                                ['number'],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text(
                              $.t('admin.accounts.poolModeRetryCountHint', {
                                default: $.DEFAULT_POOL_MODE_RETRY_COUNT,
                                max: $.MAX_POOL_MODE_RETRY_COUNT,
                              }),
                            )}
                          </p>
                        }
                      </div>
                    ) : null}
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.poolModeRetryStatusCodes'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'input',
                                placeholder: $.DEFAULT_POOL_MODE_RETRY_STATUS_CODES.join(', '),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.poolModeRetryStatusCodesInput,
                                ($next: any) => {
                                  $.poolModeRetryStatusCodesInput = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text(
                              $.t('admin.accounts.poolModeRetryStatusCodesHint', {
                                default: $.DEFAULT_POOL_MODE_RETRY_STATUS_CODES.join(', '),
                              }),
                            )}
                          </p>
                        }
                      </div>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.customErrorCodes'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.customErrorCodesHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.customErrorCodesEnabled = !$.customErrorCodesEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.customErrorCodesEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.customErrorCodesEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.customErrorCodesEnabled ? (
                      <div className="components-account-edit-account-modal__panel-13">
                        {
                          <div className="components-account-edit-account-modal__panel-14">
                            {
                              <p className="components-account-edit-account-modal__description">
                                {
                                  <Icon
                                    {...ui.props({
                                      name: 'exclamationTriangle',
                                      size: 'sm',
                                      className: 'components-account-edit-account-modal__icon-5',
                                      strokeWidth: 2,
                                    })}
                                  />
                                }{' '}
                                {ui.text($.t('admin.accounts.customErrorCodesWarning'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-9">
                            {ui.list($.commonErrorCodes, (code) => (
                              <LiquidButton
                                key={code.value}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.toggleErrorCode(code.value)
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-23',
                                    $.selectedErrorCodes.includes(code.value)
                                      ? 'components-account-edit-account-modal__action-24'
                                      : 'components-account-edit-account-modal__action-17',
                                  ],
                                })}
                              >
                                {ui.text(code.value)} {ui.text(code.label)}
                              </LiquidButton>
                            ))}
                          </div>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-8">
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'number',
                                    min: '100',
                                    max: '599',
                                    className: 'components-account-edit-account-modal__field-2 input',
                                    placeholder: $.t('admin.accounts.enterErrorCode'),
                                    onKeyUp: ui.event(['enter'], $.addCustomErrorCode),
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    $.customErrorCodeInput,
                                    ($next: any) => {
                                      $.customErrorCodeInput = $next
                                    },
                                    ['number'],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'outline',
                                  type: 'button',
                                  onClick: $.addCustomErrorCode,
                                  className:
                                    'components-account-edit-account-modal__action-3 btn btn-secondary',
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon-4"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M12 4v16m8-8H4',
                                        })}
                                      />
                                    }
                                  </svg>
                                }
                              </LiquidButton>
                            }
                          </div>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-15">
                            {ui.list(
                              $.selectedErrorCodes.sort((a, b) => a - b),
                              (code) => (
                                <span key={code} className="components-account-edit-account-modal__text">
                                  {ui.text(code)}{' '}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.removeErrorCode(code)
                                        },
                                        className: 'components-account-edit-account-modal__action-4',
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'x', size: 'sm', strokeWidth: 2 })} />}
                                    </LiquidButton>
                                  }
                                </span>
                              ),
                            )}
                            {$.selectedErrorCodes.length === 0 ? (
                              <span className="components-account-edit-account-modal__text-2">
                                {ui.text($.t('admin.accounts.noneSelectedUsesDefault'))}
                              </span>
                            ) : null}
                          </div>
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            ) : null}
            {$.headerOverrideCapable ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-10">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.headerOverride.title'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.headerOverride.hint'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.headerOverrideEnabled = !$.headerOverrideEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.headerOverrideEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.headerOverrideEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
                {$.headerOverrideEnabled ? (
                  <div className="components-account-edit-account-modal__panel-13">
                    {
                      <div className="components-account-edit-account-modal__panel-11">
                        {
                          <p className="components-account-edit-account-modal__description-5">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationCircle',
                                  size: 'sm',
                                  className: 'components-account-edit-account-modal__icon-5',
                                  strokeWidth: 2,
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.headerOverride.info'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <HeaderOverrideEditor
                        {...ui.props({
                          rows: $.headerOverrideRows,
                          onUpdateRows: ($event: any) => {
                            $.headerOverrideRows = $event
                          },
                        })}
                      />
                    }
                  </div>
                ) : null}
              </div>
            ) : null}
            {ctx.props.account.platform === 'openai' && ctx.props.account.type === 'oauth' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                {$.isOpenAIModelRestrictionDisabled ? (
                  <div className="components-account-edit-account-modal__panel-4">
                    {
                      <p className="components-account-edit-account-modal__description">
                        {ui.text($.t('admin.accounts.openai.modelRestrictionDisabledByPassthrough'))}
                      </p>
                    }
                  </div>
                ) : (
                  <>
                    {
                      <div className="components-account-edit-account-modal__panel-5">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'whitelist'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'whitelist'
                                  ? 'components-account-edit-account-modal__action-16'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {ui.text($.t('admin.accounts.modelWhitelist'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'mapping'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'mapping'
                                  ? 'components-account-edit-account-modal__action-18'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {ui.text($.t('admin.accounts.modelMapping'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.modelRestrictionMode === 'whitelist' ? (
                      <div>
                        {
                          <ModelWhitelistSelector
                            {...ui.props({
                              platform: 'openai',
                              accountId: ctx.props.account.id,
                              accountType: ctx.props.account.type,
                              modelValue: $.allowedModels,
                              onUpdateModelValue: ($next: any) => {
                                $.allowedModels = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-2">
                            {ui.text(
                              $.t('admin.accounts.selectedModels', {
                                count: $.allowedModels.length,
                              }),
                            )}{' '}
                            {$.allowedModels.length === 0 && $.modelMappings.length === 0 ? (
                              <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                            ) : null}
                          </p>
                        }
                      </div>
                    ) : (
                      <div>
                        {
                          <div className="components-account-edit-account-modal__panel-6">
                            {
                              <p className="components-account-edit-account-modal__description-3">
                                {ui.text($.t('admin.accounts.mapRequestModels'))}
                              </p>
                            }
                          </div>
                        }
                        {$.modelMappings.length > 0 ? (
                          <div className="components-account-edit-account-modal__panel-7">
                            {ui.list($.modelMappings, (mapping, index) => (
                              <div
                                key={'oauth-' + $.getModelMappingKey(mapping)}
                                className="components-account-edit-account-modal__panel-8"
                              >
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-edit-account-modal__field-2 input',
                                        placeholder: $.t('admin.accounts.requestModel'),
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        mapping.from,
                                        ($next: any) => {
                                          mapping.from = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M14 5l7 7m0 0l-7 7m7-7H3',
                                        })}
                                      />
                                    }
                                  </svg>
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-edit-account-modal__field-2 input',
                                        placeholder: $.t('admin.accounts.actualModel'),
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        mapping.to,
                                        ($next: any) => {
                                          mapping.to = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.removeModelMapping(index)
                                      },
                                      className: 'components-account-edit-account-modal__action',
                                    })}
                                  >
                                    {
                                      <svg
                                        className="components-account-edit-account-modal__icon-4"
                                        fill="none"
                                        viewBox="0 0 24 24"
                                        stroke="currentColor"
                                      >
                                        {
                                          <path
                                            {...ui.dom({
                                              strokeLinecap: 'round',
                                              strokeLinejoin: 'round',
                                              strokeWidth: '2',
                                              d: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
                                            })}
                                          />
                                        }
                                      </svg>
                                    }
                                  </LiquidButton>
                                }
                              </div>
                            ))}
                          </div>
                        ) : null}
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: $.addModelMapping,
                              className: 'components-account-edit-account-modal__action-2',
                            })}
                          >
                            {' + '}
                            {ui.text($.t('admin.accounts.addMapping'))}
                          </LiquidButton>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-9">
                            {ui.list($.presetMappings, (preset) => (
                              <LiquidButton
                                key={'oauth-' + preset.label}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.addPresetMapping(preset.from, preset.to)
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-19',
                                    preset.color,
                                  ],
                                })}
                              >
                                {' + '}
                                {ui.text(preset.label)}
                              </LiquidButton>
                            ))}
                          </div>
                        }
                      </div>
                    )}
                  </>
                )}
              </div>
            ) : null}
            {ctx.props.account.type === 'upstream' ? (
              <div className="components-account-edit-account-modal__panel">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.upstream.baseUrl'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'text',
                            className: 'input',
                            placeholder: 'https://cloudcode-pa.googleapis.com',
                          },
                          ui.control(
                            'input',
                            'text',
                            $.editBaseUrl,
                            ($next: any) => {
                              $.editBaseUrl = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.upstream.baseUrlHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.upstream.apiKey'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'password',
                            className: 'components-account-edit-account-modal__field input',
                            placeholder: 'sk-...',
                          },
                          ui.control(
                            'input',
                            'password',
                            $.editApiKey,
                            ($next: any) => {
                              $.editApiKey = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.leaveEmptyToKeep'))}</p>}
                  </div>
                }
              </div>
            ) : null}
            {(ctx.props.account.platform === 'anthropic' || ctx.props.account.platform === 'gemini') &&
            ctx.props.account.type === 'service_account' ? (
              <div className="components-account-edit-account-modal__panel">
                {$.isVertexAPIKeyMode ? (
                  <div>
                    {<label className="input-label">{'API Key'}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'password',
                            className: 'input',
                            autoComplete: 'new-password',
                            placeholder: 'AIza... / AQ.Ab...',
                          },
                          ui.control(
                            'input',
                            'password',
                            $.editApiKey,
                            ($next: any) => {
                              $.editApiKey = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.leaveEmptyToKeep'))}</p>}
                  </div>
                ) : null}
                {
                  <div className="components-account-edit-account-modal__panel-19">
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.vertexProjectId'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'components-account-edit-account-modal__field input',
                                readOnly: !$.isVertexAPIKeyMode,
                                placeholder: $.t('admin.accounts.vertexProjectIdPlaceholder'),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.editVertexProjectId,
                                ($next: any) => {
                                  $.editVertexProjectId = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {!$.isVertexAPIKeyMode ? (
                          <p className="input-hint">{ui.text($.t('admin.accounts.vertexSaJsonEditHint'))}</p>
                        ) : null}
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.vertexLocation'))}
                          </label>
                        }
                        {
                          <Select
                            {...ui.props({
                              className: 'components-account-edit-account-modal__field input',
                              options: $.VERTEX_LOCATION_SELECT_OPTIONS,
                              searchable: true,
                              modelValue: $.editVertexLocation,
                              onUpdateModelValue: ($next: any) => {
                                $.editVertexLocation = $next
                              },
                            })}
                          />
                        }
                        {<p className="input-hint">{ui.text($.t('admin.accounts.vertexLocationHint'))}</p>}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                    {
                      <div className="components-account-edit-account-modal__panel-5">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'whitelist'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'whitelist'
                                  ? 'components-account-edit-account-modal__action-16'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {
                              <svg
                                className="components-account-edit-account-modal__icon"
                                fill="none"
                                viewBox="0 0 24 24"
                                stroke="currentColor"
                              >
                                {
                                  <path
                                    {...ui.dom({
                                      strokeLinecap: 'round',
                                      strokeLinejoin: 'round',
                                      strokeWidth: '2',
                                      d: 'M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z',
                                    })}
                                  />
                                }
                              </svg>
                            }{' '}
                            {ui.text($.t('admin.accounts.modelWhitelist'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'mapping'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'mapping'
                                  ? 'components-account-edit-account-modal__action-18'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {
                              <svg
                                className="components-account-edit-account-modal__icon"
                                fill="none"
                                viewBox="0 0 24 24"
                                stroke="currentColor"
                              >
                                {
                                  <path
                                    {...ui.dom({
                                      strokeLinecap: 'round',
                                      strokeLinejoin: 'round',
                                      strokeWidth: '2',
                                      d: 'M8 7h12m0 0l-4-4m4 4l-4 4m0 6H4m0 0l4 4m-4-4l4-4',
                                    })}
                                  />
                                }
                              </svg>
                            }{' '}
                            {ui.text($.t('admin.accounts.modelMapping'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.modelRestrictionMode === 'whitelist' ? (
                      <div>
                        {
                          <ModelWhitelistSelector
                            {...ui.props({
                              platform: 'openai',
                              accountId: ctx.props.account.id,
                              accountType: ctx.props.account.type,
                              modelValue: $.allowedModels,
                              onUpdateModelValue: ($next: any) => {
                                $.allowedModels = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-2">
                            {ui.text(
                              $.t('admin.accounts.selectedModels', {
                                count: $.allowedModels.length,
                              }),
                            )}{' '}
                            {$.allowedModels.length === 0 && $.modelMappings.length === 0 ? (
                              <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                            ) : null}
                          </p>
                        }
                      </div>
                    ) : (
                      <div>
                        {
                          <div className="components-account-edit-account-modal__panel-6">
                            {
                              <p className="components-account-edit-account-modal__description-3">
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon-2"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z',
                                        })}
                                      />
                                    }
                                  </svg>
                                }{' '}
                                {ui.text($.t('admin.accounts.mapRequestModels'))}
                              </p>
                            }
                          </div>
                        }
                        {$.modelMappings.length > 0 ? (
                          <div className="components-account-edit-account-modal__panel-7">
                            {ui.list($.modelMappings, (mapping, index) => (
                              <div
                                key={$.getModelMappingKey(mapping)}
                                className="components-account-edit-account-modal__panel-8"
                              >
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-edit-account-modal__field-2 input',
                                        placeholder: $.t('admin.accounts.requestModel'),
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        mapping.from,
                                        ($next: any) => {
                                          mapping.from = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <svg
                                    className="components-account-edit-account-modal__icon-3"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2',
                                          d: 'M14 5l7 7m0 0l-7 7m7-7H3',
                                        })}
                                      />
                                    }
                                  </svg>
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-edit-account-modal__field-2 input',
                                        placeholder: $.t('admin.accounts.actualModel'),
                                      },
                                      ui.control(
                                        'input',
                                        'text',
                                        mapping.to,
                                        ($next: any) => {
                                          mapping.to = $next
                                        },
                                        [],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.removeModelMapping(index)
                                      },
                                      className: 'components-account-edit-account-modal__action',
                                    })}
                                  >
                                    {
                                      <svg
                                        className="components-account-edit-account-modal__icon-4"
                                        fill="none"
                                        viewBox="0 0 24 24"
                                        stroke="currentColor"
                                      >
                                        {
                                          <path
                                            {...ui.dom({
                                              strokeLinecap: 'round',
                                              strokeLinejoin: 'round',
                                              strokeWidth: '2',
                                              d: 'M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16',
                                            })}
                                          />
                                        }
                                      </svg>
                                    }
                                  </LiquidButton>
                                }
                              </div>
                            ))}
                          </div>
                        ) : null}
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: $.addModelMapping,
                              className: 'components-account-edit-account-modal__action-2',
                            })}
                          >
                            {
                              <svg
                                className="components-account-edit-account-modal__icon-2"
                                fill="none"
                                viewBox="0 0 24 24"
                                stroke="currentColor"
                              >
                                {
                                  <path
                                    {...ui.dom({
                                      strokeLinecap: 'round',
                                      strokeLinejoin: 'round',
                                      strokeWidth: '2',
                                      d: 'M12 4v16m8-8H4',
                                    })}
                                  />
                                }
                              </svg>
                            }{' '}
                            {ui.text($.t('admin.accounts.addMapping'))}
                          </LiquidButton>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-9">
                            {ui.list($.presetMappings, (preset) => (
                              <LiquidButton
                                key={preset.label}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.addPresetMapping(preset.from, preset.to)
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-19',
                                    preset.color,
                                  ],
                                })}
                              >
                                {' + '}
                                {ui.text(preset.label)}
                              </LiquidButton>
                            ))}
                          </div>
                        }
                      </div>
                    )}
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account.type === 'bedrock' ? (
              <div className="components-account-edit-account-modal__panel">
                {!$.isBedrockAPIKeyMode ? (
                  <>
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.bedrockAccessKeyId'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'components-account-edit-account-modal__field input',
                                placeholder: 'AKIA...',
                              },
                              ui.control(
                                'input',
                                'text',
                                $.editBedrockAccessKeyId,
                                ($next: any) => {
                                  $.editBedrockAccessKeyId = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.bedrockSecretAccessKey'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'password',
                                className: 'components-account-edit-account-modal__field input',
                                placeholder: $.t('admin.accounts.bedrockSecretKeyLeaveEmpty'),
                              },
                              ui.control(
                                'input',
                                'password',
                                $.editBedrockSecretAccessKey,
                                ($next: any) => {
                                  $.editBedrockSecretAccessKey = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="input-hint">
                            {ui.text($.t('admin.accounts.bedrockSecretKeyLeaveEmpty'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div>
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.bedrockSessionToken'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'password',
                                className: 'components-account-edit-account-modal__field input',
                                placeholder: $.t('admin.accounts.bedrockSecretKeyLeaveEmpty'),
                              },
                              ui.control(
                                'input',
                                'password',
                                $.editBedrockSessionToken,
                                ($next: any) => {
                                  $.editBedrockSessionToken = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="input-hint">
                            {ui.text($.t('admin.accounts.bedrockSessionTokenHint'))}
                          </p>
                        }
                      </div>
                    }
                  </>
                ) : null}
                {$.isBedrockAPIKeyMode ? (
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.bedrockApiKeyInput'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'password',
                            className: 'components-account-edit-account-modal__field input',
                            placeholder: $.t('admin.accounts.bedrockApiKeyLeaveEmpty'),
                          },
                          ui.control(
                            'input',
                            'password',
                            $.editBedrockApiKeyValue,
                            ($next: any) => {
                              $.editBedrockApiKeyValue = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.bedrockApiKeyLeaveEmpty'))}</p>}
                  </div>
                ) : null}
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.bedrockRegion'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          { type: 'text', className: 'input', placeholder: 'us-east-1' },
                          ui.control(
                            'input',
                            'text',
                            $.editBedrockRegion,
                            ($next: any) => {
                              $.editBedrockRegion = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.bedrockRegionHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {
                      <label className="components-account-edit-account-modal__label-2">
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'checkbox',
                                className: 'components-account-edit-account-modal__field-3',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.editBedrockForceGlobal,
                                ($next: any) => {
                                  $.editBedrockForceGlobal = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <span className="components-account-edit-account-modal__text-3">
                            {ui.text($.t('admin.accounts.bedrockForceGlobal'))}
                          </span>
                        }
                      </label>
                    }
                    {
                      <p className="components-account-edit-account-modal__description-6 input-hint">
                        {ui.text($.t('admin.accounts.bedrockForceGlobalHint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                    {
                      <div className="components-account-edit-account-modal__panel-5">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'whitelist'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'whitelist'
                                  ? 'components-account-edit-account-modal__action-16'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {ui.text($.t('admin.accounts.modelWhitelist'))}
                          </LiquidButton>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'mapping'
                              },
                              className: [
                                'components-account-edit-account-modal__action-15',
                                $.modelRestrictionMode === 'mapping'
                                  ? 'components-account-edit-account-modal__action-18'
                                  : 'components-account-edit-account-modal__action-17',
                              ],
                            })}
                          >
                            {ui.text($.t('admin.accounts.modelMapping'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.modelRestrictionMode === 'whitelist' ? (
                      <div>
                        {
                          <ModelWhitelistSelector
                            {...ui.props({
                              platform: 'anthropic',
                              modelValue: $.allowedModels,
                              onUpdateModelValue: ($next: any) => {
                                $.allowedModels = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-2">
                            {ui.text(
                              $.t('admin.accounts.selectedModels', {
                                count: $.allowedModels.length,
                              }),
                            )}{' '}
                            {$.allowedModels.length === 0 && $.modelMappings.length === 0 ? (
                              <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                            ) : null}
                          </p>
                        }
                      </div>
                    ) : (
                      <div className="components-account-edit-account-modal__panel-13">
                        {ui.list($.modelMappings, (mapping, index) => (
                          <div
                            key={$.getModelMappingKey(mapping)}
                            className="components-account-edit-account-modal__panel-8"
                          >
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-edit-account-modal__field-2 input',
                                    placeholder: $.t('admin.accounts.fromModel'),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    mapping.from,
                                    ($next: any) => {
                                      mapping.from = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {<span className="components-account-edit-account-modal__text-4">{'→'}</span>}
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-edit-account-modal__field-2 input',
                                    placeholder: $.t('admin.accounts.toModel'),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    mapping.to,
                                    ($next: any) => {
                                      mapping.to = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.modelMappings.splice(index, 1)
                                  },
                                  className: 'components-account-edit-account-modal__action-5',
                                })}
                              >
                                {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                              </LiquidButton>
                            }
                          </div>
                        ))}
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'outline',
                              type: 'button',
                              onClick: () => {
                                $.modelMappings.push({
                                  from: '',
                                  to: '',
                                })
                              },
                              className: 'components-account-edit-account-modal__action-6 btn btn-secondary',
                            })}
                          >
                            {' + '}
                            {ui.text($.t('admin.accounts.addMapping'))}
                          </LiquidButton>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-9">
                            {ui.list($.bedrockPresets, (preset) => (
                              <LiquidButton
                                key={preset.from}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.modelMappings.push({
                                      from: preset.from,
                                      to: preset.to,
                                    })
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-19',
                                    preset.color,
                                  ],
                                })}
                              >
                                {' + '}
                                {ui.text(preset.label)}
                              </LiquidButton>
                            ))}
                          </div>
                        }
                      </div>
                    )}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-3">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.poolMode'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.poolModeHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.poolModeEnabled = !$.poolModeEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.poolModeEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.poolModeEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-11">
                        {
                          <p className="components-account-edit-account-modal__description-5">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationCircle',
                                  size: 'sm',
                                  className: 'components-account-edit-account-modal__icon-5',
                                  strokeWidth: 2,
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.poolModeInfo'))}
                          </p>
                        }
                      </div>
                    ) : null}
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.poolModeRetryCount'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'number',
                                min: '0',
                                max: $.MAX_POOL_MODE_RETRY_COUNT,
                                step: '1',
                                className: 'input',
                              },
                              ui.control(
                                'input',
                                'number',
                                $.poolModeRetryCount,
                                ($next: any) => {
                                  $.poolModeRetryCount = $next
                                },
                                ['number'],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text(
                              $.t('admin.accounts.poolModeRetryCountHint', {
                                default: $.DEFAULT_POOL_MODE_RETRY_COUNT,
                                max: $.MAX_POOL_MODE_RETRY_COUNT,
                              }),
                            )}
                          </p>
                        }
                      </div>
                    ) : null}
                    {$.poolModeEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.poolModeRetryStatusCodes'))}
                          </label>
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'input',
                                placeholder: $.DEFAULT_POOL_MODE_RETRY_STATUS_CODES.join(', '),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.poolModeRetryStatusCodesInput,
                                ($next: any) => {
                                  $.poolModeRetryStatusCodesInput = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text(
                              $.t('admin.accounts.poolModeRetryStatusCodesHint', {
                                default: $.DEFAULT_POOL_MODE_RETRY_STATUS_CODES.join(', '),
                              }),
                            )}
                          </p>
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            ) : null}
            {
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-10">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.tempUnschedulable.title'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.tempUnschedulable.hint'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.tempUnschedEnabled = !$.tempUnschedEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.tempUnschedEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.tempUnschedEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
                {$.tempUnschedEnabled ? (
                  <div className="components-account-edit-account-modal__panel-13">
                    {
                      <div className="components-account-edit-account-modal__panel-11">
                        {
                          <p className="components-account-edit-account-modal__description-5">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationTriangle',
                                  size: 'sm',
                                  className: 'components-account-edit-account-modal__icon-5',
                                  strokeWidth: 2,
                                })}
                              />
                            }{' '}
                            {ui.text($.t('admin.accounts.tempUnschedulable.notice'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-9">
                        {ui.list($.tempUnschedPresets, (preset) => (
                          <LiquidButton
                            key={preset.label}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.addTempUnschedRule(preset.rule)
                              },
                              className: 'components-account-edit-account-modal__action-8',
                            })}
                          >
                            {' + '}
                            {ui.text(preset.label)}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {$.tempUnschedRules.length > 0 ? (
                      <div className="components-account-edit-account-modal__panel-13">
                        {ui.list($.tempUnschedRules, (rule, index) => (
                          <div
                            key={$.getTempUnschedRuleKey(rule)}
                            className="components-account-edit-account-modal__panel-23"
                          >
                            {
                              <div className="components-account-edit-account-modal__panel-24">
                                {
                                  <span className="components-account-edit-account-modal__text-5">
                                    {ui.text(
                                      $.t('admin.accounts.tempUnschedulable.ruleIndex', {
                                        index: index + 1,
                                      }),
                                    )}
                                  </span>
                                }
                                {
                                  <div className="components-account-edit-account-modal__panel-8">
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          disabled: index === 0,
                                          onClick: () => {
                                            $.moveTempUnschedRule(index, -1)
                                          },
                                          className: 'components-account-edit-account-modal__action-9',
                                        })}
                                      >
                                        {
                                          <Icon
                                            {...ui.props({ name: 'chevronUp', size: 'sm', strokeWidth: 2 })}
                                          />
                                        }
                                      </LiquidButton>
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          disabled: index === $.tempUnschedRules.length - 1,
                                          onClick: () => {
                                            $.moveTempUnschedRule(index, 1)
                                          },
                                          className: 'components-account-edit-account-modal__action-9',
                                        })}
                                      >
                                        {
                                          <svg
                                            className="components-account-edit-account-modal__icon-4"
                                            fill="none"
                                            viewBox="0 0 24 24"
                                            stroke="currentColor"
                                          >
                                            {
                                              <path
                                                {...ui.dom({
                                                  strokeLinecap: 'round',
                                                  strokeLinejoin: 'round',
                                                  strokeWidth: '2',
                                                  d: 'M19 9l-7 7-7-7',
                                                })}
                                              />
                                            }
                                          </svg>
                                        }
                                      </LiquidButton>
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          onClick: () => {
                                            $.removeTempUnschedRule(index)
                                          },
                                          className: 'components-account-edit-account-modal__action-10',
                                        })}
                                      >
                                        {<Icon {...ui.props({ name: 'x', size: 'sm', strokeWidth: 2 })} />}
                                      </LiquidButton>
                                    }
                                  </div>
                                }
                              </div>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-25">
                                {
                                  <div>
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.errorCode'))}
                                      </label>
                                    }
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'number',
                                            min: '100',
                                            max: '599',
                                            className: 'input',
                                            placeholder: $.t(
                                              'admin.accounts.tempUnschedulable.errorCodePlaceholder',
                                            ),
                                          },
                                          ui.control(
                                            'input',
                                            'number',
                                            rule.error_code,
                                            ($next: any) => {
                                              rule.error_code = $next
                                            },
                                            ['number'],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div>
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.durationMinutes'))}
                                      </label>
                                    }
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'number',
                                            min: '1',
                                            className: 'input',
                                            placeholder: $.t(
                                              'admin.accounts.tempUnschedulable.durationPlaceholder',
                                            ),
                                          },
                                          ui.control(
                                            'input',
                                            'number',
                                            rule.duration_minutes,
                                            ($next: any) => {
                                              rule.duration_minutes = $next
                                            },
                                            ['number'],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div>
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.scope'))}
                                      </label>
                                    }
                                    {
                                      <Select
                                        {...ui.props({
                                          options: [
                                            {
                                              value: '',
                                              label: $.t('admin.accounts.tempUnschedulable.scopeLegacy'),
                                            },
                                            {
                                              value: 'account',
                                              label: $.t('admin.accounts.tempUnschedulable.scopeAccount'),
                                            },
                                            {
                                              value: 'model',
                                              label: $.t('admin.accounts.tempUnschedulable.scopeModel'),
                                            },
                                          ],
                                          modelValue: rule.scope,
                                          onUpdateModelValue: ($next: any) => {
                                            rule.scope = $next
                                          },
                                        })}
                                      />
                                    }
                                  </div>
                                }
                                {
                                  <div className="components-account-edit-account-modal__panel-26">
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.keywords'))}
                                      </label>
                                    }
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'text',
                                            className: 'input',
                                            placeholder: $.t(
                                              'admin.accounts.tempUnschedulable.keywordsPlaceholder',
                                            ),
                                          },
                                          ui.control(
                                            'input',
                                            'text',
                                            rule.keywords,
                                            ($next: any) => {
                                              rule.keywords = $next
                                            },
                                            [],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <p className="input-hint">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.keywordsHint'))}
                                      </p>
                                    }
                                  </div>
                                }
                                {
                                  <div className="components-account-edit-account-modal__panel-26">
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.description'))}
                                      </label>
                                    }
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'text',
                                            className: 'input',
                                            placeholder: $.t(
                                              'admin.accounts.tempUnschedulable.descriptionPlaceholder',
                                            ),
                                          },
                                          ui.control(
                                            'input',
                                            'text',
                                            rule.description,
                                            ($next: any) => {
                                              rule.description = $next
                                            },
                                            [],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.addTempUnschedRule()
                          },
                          className: 'components-account-edit-account-modal__action-11',
                        })}
                      >
                        {
                          <svg
                            className="components-account-edit-account-modal__icon-2"
                            fill="none"
                            viewBox="0 0 24 24"
                            stroke="currentColor"
                          >
                            {
                              <path
                                {...ui.dom({
                                  strokeLinecap: 'round',
                                  strokeLinejoin: 'round',
                                  strokeWidth: '2',
                                  d: 'M12 4v16m8-8H4',
                                })}
                              />
                            }
                          </svg>
                        }{' '}
                        {ui.text($.t('admin.accounts.tempUnschedulable.addRule'))}
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            }
            {$.supportsAccountSchedulingThresholdOverride ? (
              <div
                className="components-account-edit-account-modal__panel-3"
                data-testid="account-scheduling-threshold-section"
              >
                {
                  <div className="components-account-edit-account-modal__panel-10">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.accountSchedulingThresholdOverride'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.accountSchedulingThresholdOverrideHint'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-testid': 'account-scheduling-threshold-override-enabled',
                            type: 'checkbox',
                            className: 'components-account-edit-account-modal__field-4',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.accountSchedulingThresholdOverrideEnabled,
                            ($next: any) => {
                              $.accountSchedulingThresholdOverrideEnabled = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {$.accountSchedulingThresholdOverrideEnabled ? (
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.accountSchedulingThresholdOverrideValue'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            'data-testid': 'account-scheduling-threshold-override-value',
                            type: 'number',
                            min: '1',
                            max: '100',
                            className: 'input',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.accountSchedulingThresholdOverrideValue,
                            ($next: any) => {
                              $.accountSchedulingThresholdOverrideValue = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t('admin.accounts.accountSchedulingThresholdOverrideDisabledHint'))}
                      </p>
                    }
                  </div>
                ) : null}
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.interceptWarmupRequests'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.interceptWarmupRequestsDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.interceptWarmupRequests = !$.interceptWarmupRequests
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.interceptWarmupRequests
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.interceptWarmupRequests
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {!$.isSparkShadow ? (
              <div>
                {
                  <div className="components-account-edit-account-modal__panel-28">
                    {
                      <label className="components-account-edit-account-modal__label input-label">
                        {ui.text($.t('admin.accounts.proxy'))}
                      </label>
                    }
                    {<ProxyAdBanner />}
                  </div>
                }
                {
                  <ProxySelector
                    {...ui.props({
                      proxies: ctx.props.proxies,
                      modelValue: $.form.proxy_id,
                      onUpdateModelValue: ($next: any) => {
                        $.form.proxy_id = $next
                      },
                    })}
                  />
                }
              </div>
            ) : null}
            {
              <UpstreamRequestIdHeaderField
                {...ui.props({
                  platform: ctx.props.account.platform,
                  type: ctx.props.account.type,
                  modelValue: $.upstreamRequestIdHeader,
                  onUpdateModelValue: ($next: any) => {
                    $.upstreamRequestIdHeader = $next
                  },
                })}
              />
            }
            {
              <div className="components-account-edit-account-modal__panel-29">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.concurrency'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '1',
                            className: 'input',
                            onInput: () => {
                              $.form.concurrency = Math.max(1, $.form.concurrency || 1)
                            },
                          },
                          ui.control(
                            'input',
                            'number',
                            $.form.concurrency,
                            ($next: any) => {
                              $.form.concurrency = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.loadFactor'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '1',
                            className: 'input',
                            placeholder: String($.form.concurrency || 1),
                            onInput: () => {
                              $.form.load_factor =
                                $.form.load_factor && $.form.load_factor >= 1 ? $.form.load_factor : null
                            },
                          },
                          ui.control(
                            'input',
                            'number',
                            $.form.load_factor,
                            ($next: any) => {
                              $.form.load_factor = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.loadFactorHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.priority'))}</label>}
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '0',
                            className: 'input',
                            'data-tour': 'account-form-priority',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.form.priority,
                            ($next: any) => {
                              $.form.priority = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.priorityHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.billingRateMultiplier'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '0',
                            step: '0.001',
                            className: 'components-account-edit-account-modal__field-5 input',
                            'data-testid': 'account-rate-multiplier',
                            disabled: $.upstreamBillingRateSyncEnabled,
                          },
                          ui.control(
                            'input',
                            'number',
                            $.form.rate_multiplier,
                            ($next: any) => {
                              $.form.rate_multiplier = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <p className="input-hint">
                        {ui.text(
                          $.t(
                            $.upstreamBillingRateSyncEnabled
                              ? 'admin.accounts.upstreamBilling.syncRateManagedHint'
                              : 'admin.accounts.billingRateMultiplierHint',
                          ),
                        )}
                      </p>
                    }
                    {ctx.props.account?.type === 'apikey' ? (
                      <div className="components-account-edit-account-modal__panel-30">
                        {
                          <div className="components-account-edit-account-modal__panel-17">
                            {
                              <p className="components-account-edit-account-modal__description-8">
                                {ui.text($.t('admin.accounts.upstreamBilling.syncRate'))}
                              </p>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.upstreamBilling.syncRateHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <Toggle
                            {...ui.props({
                              modelValue: $.upstreamBillingRateSyncEnabled,
                              'data-testid': 'upstream-billing-rate-sync',
                              'aria-label': $.t('admin.accounts.upstreamBilling.syncRate'),
                              onUpdateModelValue: $.handleUpstreamBillingRateSyncChange,
                            })}
                          />
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            }
            {
              <div className="components-account-edit-account-modal__panel-3">
                {<label className="input-label">{ui.text($.t('admin.accounts.expiresAt'))}</label>}
                {
                  <DateTimePicker
                    {...ui.props({
                      type: 'datetime-local',
                      className: 'input',
                      modelValue: $.expiresAtInput,
                      onUpdateModelValue: ($next: any) => {
                        $.expiresAtInput = $next
                      },
                    })}
                  />
                }
                {
                  <p className="input-hint">
                    {ui.text($.t('admin.accounts.expiresAtHint'))}{' '}
                    {ui.text(
                      $.t('admin.accounts.expiresAtTimezoneHint', {
                        timezone: $.browserTimeZone,
                      }),
                    )}
                  </p>
                }
              </div>
            }
            {ctx.props.account?.platform === 'openai' ? (
              <OpenAIImageSizeTiersField
                {...ui.props({
                  className: 'mb-4',
                  modelValue: $.openAIImageSizeTiers,
                  onUpdateModelValue: ($next: any) => {
                    $.openAIImageSizeTiers = $next
                  },
                })}
              />
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.oauthPassthrough'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.oauthPassthroughDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.openaiPassthroughEnabled = !$.openaiPassthroughEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.openaiPassthroughEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.openaiPassthroughEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' && ctx.props.account?.type === 'oauth' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.flattenNamespaces'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.flattenNamespacesDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          'data-testid': 'edit-openai-flatten-namespaces-toggle',
                          onClick: () => {
                            $.openaiFlattenNamespacesEnabled = !$.openaiFlattenNamespacesEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.openaiFlattenNamespacesEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.openaiFlattenNamespacesEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-31">
                    {
                      <div className="components-account-edit-account-modal__panel-32">
                        {
                          <div className="components-account-edit-account-modal__panel-33">
                            {<Icon {...ui.props({ name: 'sparkles', size: 'sm' })} />}
                          </div>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-34">
                            {
                              <div className="components-account-edit-account-modal__panel-35">
                                {
                                  <label className="components-account-edit-account-modal__label input-label">
                                    {ui.text($.t('admin.accounts.openai.codexImageTool'))}
                                  </label>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-account-edit-account-modal__text-6',
                                        $.codexImageToolBadgeClass,
                                      ],
                                    })}
                                  >
                                    {ui.text($.codexImageToolBadgeLabel)}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-9">
                                {ui.text($.t('admin.accounts.openai.codexImageToolDesc'))}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-36">
                        {
                          <div className="components-account-edit-account-modal__panel-37">
                            {ui.list($.codexImageToolOptions, (option) => (
                              <LiquidButton
                                key={option.value}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  'data-testid': `codex-image-tool-${option.value}`,
                                  onClick: () => {
                                    $.codexImageToolMode = option.value
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-25',
                                    $.codexImageToolMode === option.value
                                      ? option.selectedCardClass
                                      : 'components-account-edit-account-modal__action-26',
                                  ],
                                })}
                              >
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-account-edit-account-modal__text-18',
                                        $.codexImageToolMode === option.value
                                          ? option.selectedDotClass
                                          : 'components-account-edit-account-modal__text-19',
                                      ],
                                    })}
                                  >
                                    {<Icon {...ui.props({ name: 'check', size: 'xs', strokeWidth: 2 })} />}
                                  </span>
                                }
                                {
                                  <span className="components-account-edit-account-modal__panel-17">
                                    {
                                      <span className="components-account-edit-account-modal__text-7">
                                        {ui.text(option.label)}
                                      </span>
                                    }
                                    {
                                      <span className="components-account-edit-account-modal__text-8">
                                        {ui.text(option.description)}
                                      </span>
                                    }
                                  </span>
                                }
                              </LiquidButton>
                            ))}
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.wsMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.wsModeDesc'))}
                          </p>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t($.openAIWSModeConcurrencyHintKey))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-38">
                        {
                          <Select
                            {...ui.props({
                              'data-testid': 'edit-openai-ws-mode-select',
                              options: $.openAIWSModeOptions,
                              modelValue: $.openaiResponsesWebSocketV2Mode,
                              onUpdateModelValue: ($next: any) => {
                                $.openaiResponsesWebSocketV2Mode = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' && ctx.props.account?.type === 'apikey' ? (
              <div className="components-account-edit-account-modal__panel-39">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.responsesMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.responsesModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-40">
                        {
                          <Select
                            {...ui.props({
                              options: $.openAIResponsesModeOptions,
                              disabled: !$.openAITextGenerationCapabilityEnabled,
                              'data-testid': 'openai-responses-mode-select',
                              modelValue: $.openAIResponsesMode,
                              onUpdateModelValue: ($next: any) => {
                                $.openAIResponsesMode = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
                {$.openAITextGenerationCapabilityEnabled ? (
                  <div className="components-account-edit-account-modal__panel-41">
                    {
                      <span className="components-account-edit-account-modal__text-9">
                        {ui.text($.t($.openAIResponsesStatusKey))}
                      </span>
                    }
                  </div>
                ) : (
                  <div
                    className="components-account-edit-account-modal__panel-42"
                    data-testid="openai-responses-mode-not-applicable"
                  >
                    {ui.text($.t('admin.accounts.openai.responsesModeTextDisabledHint'))}
                  </div>
                )}
                {
                  <div>
                    {
                      <label className="components-account-edit-account-modal__label-3 input-label">
                        {ui.text($.t('admin.accounts.openai.endpointCapabilities'))}
                      </label>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-37">
                        {ui.list($.openAIEndpointCapabilityOptions, (option) => (
                          <label
                            key={option.value}
                            className="components-account-edit-account-modal__label-4"
                          >
                            {
                              <input
                                {...ui.dom({
                                  type: 'checkbox',
                                  className: 'components-account-edit-account-modal__field-3',
                                  'data-testid': `openai-endpoint-capability-${option.value}`,
                                  checked: $.openAIEndpointCapabilities.includes(option.value),
                                  onNativeChange: ($event: any) => {
                                    $.toggleOpenAIEndpointCapability(option.value, $event)
                                  },
                                })}
                              />
                            }
                            {
                              <span className="components-account-edit-account-modal__text-10">
                                {ui.text(option.label)}
                              </span>
                            }
                          </label>
                        ))}
                      </div>
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t('admin.accounts.openai.endpointCapabilitiesDesc'))}
                      </p>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' && ctx.props.account?.type === 'apikey' ? (
              <div className="flex items-center justify-between gap-4 border-t border-gray-200 pt-4 dark:border-dark-600">
                {
                  <div>
                    {
                      <label className="input-label mb-0">
                        {ui.text($.t('admin.accounts.openai.imagesUrlToB64Json'))}
                      </label>
                    }
                    {
                      <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                        {ui.text($.t('admin.accounts.openai.imagesUrlToB64JsonDesc'))}
                      </p>
                    }
                  </div>
                }
                {
                  <button
                    {...ui.dom({
                      type: 'button',
                      'data-testid': 'openai-images-url-to-b64-json-toggle',
                      role: 'switch',
                      'aria-checked': $.openAIImagesUrlToB64JsonEnabled,
                      onClick: () => {
                        $.openAIImagesUrlToB64JsonEnabled = !$.openAIImagesUrlToB64JsonEnabled
                      },
                      className: [
                        'relative inline-flex h-6 w-11 flex-shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 ease-in-out focus:outline-none focus:ring-2 focus:ring-primary-500 focus:ring-offset-2',
                        $.openAIImagesUrlToB64JsonEnabled ? 'bg-primary-600' : 'bg-gray-200 dark:bg-dark-600',
                      ],
                    })}
                  >
                    {
                      <span
                        {...ui.dom({
                          className: [
                            'pointer-events-none inline-block h-5 w-5 transform rounded-full bg-white shadow ring-0 transition duration-200 ease-in-out',
                            $.openAIImagesUrlToB64JsonEnabled ? 'translate-x-5' : 'translate-x-0',
                          ],
                        })}
                      />
                    }
                  </button>
                }
              </div>
            ) : null}
            {ctx.props.account?.type === 'apikey' ? (
              <div className="components-account-edit-account-modal__panel-43">
                {
                  <div>
                    {
                      <label className="components-account-edit-account-modal__label input-label">
                        {ui.text($.t('admin.accounts.upstreamBilling.autoProbe'))}
                      </label>
                    }
                    {
                      <p className="components-account-edit-account-modal__description-4">
                        {ui.text($.t('admin.accounts.upstreamBilling.autoProbeHint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <Toggle
                    {...ui.props({
                      modelValue: $.upstreamBillingAutoProbeEnabled,
                      'data-testid': 'upstream-billing-auto-probe',
                      'aria-label': $.t('admin.accounts.upstreamBilling.autoProbe'),
                      onUpdateModelValue: $.handleUpstreamBillingAutoProbeChange,
                    })}
                  />
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' && ctx.props.account?.type === 'apikey' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.anthropic.apiKeyPassthrough'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.anthropic.apiKeyPassthroughDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.anthropicPassthroughEnabled = !$.anthropicPassthroughEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.anthropicPassthroughEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.anthropicPassthroughEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' && ctx.props.account?.type === 'apikey' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.anthropic.apiKeyAuthScheme'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.anthropic.apiKeyAuthSchemeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <Select
                        {...ui.props({
                          className: 'components-account-edit-account-modal__field-6',
                          options: [
                            {
                              value: 'x_api_key',
                              label: $.t('admin.accounts.anthropic.apiKeyAuthSchemeXApiKey'),
                            },
                            {
                              value: 'authorization_bearer',
                              label: $.t('admin.accounts.anthropic.apiKeyAuthSchemeBearer'),
                            },
                          ],
                          modelValue: $.anthropicAPIKeyAuthScheme,
                          onUpdateModelValue: ($next: any) => {
                            $.anthropicAPIKeyAuthScheme = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' &&
            ctx.props.account?.type === 'apikey' &&
            $.webSearchGlobalEnabled ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.anthropic.webSearchEmulation'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.anthropic.webSearchEmulationDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <Select
                        {...ui.props({
                          className: 'components-account-edit-account-modal__field-7',
                          options: [
                            {
                              value: 'default',
                              label: $.t('admin.accounts.anthropic.webSearchDefault'),
                            },
                            {
                              value: 'enabled',
                              label: $.t('admin.accounts.anthropic.webSearchEnabled'),
                            },
                            {
                              value: 'disabled',
                              label: $.t('admin.accounts.anthropic.webSearchDisabled'),
                            },
                          ],
                          modelValue: $.webSearchEmulationMode,
                          onUpdateModelValue: ($next: any) => {
                            $.webSearchEmulationMode = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' &&
            (ctx.props.account?.type === 'apikey' || ctx.props.account?.type === 'bedrock') ? (
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-44">
                    {
                      <h3 className="components-account-edit-account-modal__heading input-label">
                        {ui.text($.t('admin.accounts.quotaControl.title'))}
                      </h3>
                    }
                    {
                      <p className="components-account-edit-account-modal__description-4">
                        {ui.text($.t('admin.accounts.quotaControl.hint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <QuotaLimitCard
                    {...ui.props({
                      totalLimit: $.editQuotaLimit,
                      dailyLimit: $.editQuotaDailyLimit,
                      weeklyLimit: $.editQuotaWeeklyLimit,
                      dailyResetMode: $.editDailyResetMode,
                      dailyResetHour: $.editDailyResetHour,
                      weeklyResetMode: $.editWeeklyResetMode,
                      weeklyResetDay: $.editWeeklyResetDay,
                      weeklyResetHour: $.editWeeklyResetHour,
                      resetTimezone: $.editResetTimezone,
                      quotaNotifyGlobalEnabled: $.quotaNotifyGlobalEnabled,
                      quotaNotifyDailyEnabled: $.quotaNotifyState.daily.enabled,
                      quotaNotifyDailyThreshold: $.quotaNotifyState.daily.threshold,
                      quotaNotifyDailyThresholdType: $.quotaNotifyState.daily.thresholdType,
                      quotaNotifyWeeklyEnabled: $.quotaNotifyState.weekly.enabled,
                      quotaNotifyWeeklyThreshold: $.quotaNotifyState.weekly.threshold,
                      quotaNotifyWeeklyThresholdType: $.quotaNotifyState.weekly.thresholdType,
                      quotaNotifyTotalEnabled: $.quotaNotifyState.total.enabled,
                      quotaNotifyTotalThreshold: $.quotaNotifyState.total.threshold,
                      quotaNotifyTotalThresholdType: $.quotaNotifyState.total.thresholdType,
                      onUpdateTotalLimit: ($event: any) => {
                        $.editQuotaLimit = $event
                      },
                      onUpdateDailyLimit: ($event: any) => {
                        $.editQuotaDailyLimit = $event
                      },
                      onUpdateWeeklyLimit: ($event: any) => {
                        $.editQuotaWeeklyLimit = $event
                      },
                      onUpdateDailyResetMode: ($event: any) => {
                        $.editDailyResetMode = $event
                      },
                      onUpdateDailyResetHour: ($event: any) => {
                        $.editDailyResetHour = $event
                      },
                      onUpdateWeeklyResetMode: ($event: any) => {
                        $.editWeeklyResetMode = $event
                      },
                      onUpdateWeeklyResetDay: ($event: any) => {
                        $.editWeeklyResetDay = $event
                      },
                      onUpdateWeeklyResetHour: ($event: any) => {
                        $.editWeeklyResetHour = $event
                      },
                      onUpdateResetTimezone: ($event: any) => {
                        $.editResetTimezone = $event
                      },
                      onUpdateQuotaNotifyDailyEnabled: ($event: any) => {
                        $.quotaNotifyState.daily.enabled = $event
                      },
                      onUpdateQuotaNotifyDailyThreshold: ($event: any) => {
                        $.quotaNotifyState.daily.threshold = $event
                      },
                      onUpdateQuotaNotifyDailyThresholdType: ($event: any) => {
                        $.quotaNotifyState.daily.thresholdType = $event
                      },
                      onUpdateQuotaNotifyWeeklyEnabled: ($event: any) => {
                        $.quotaNotifyState.weekly.enabled = $event
                      },
                      onUpdateQuotaNotifyWeeklyThreshold: ($event: any) => {
                        $.quotaNotifyState.weekly.threshold = $event
                      },
                      onUpdateQuotaNotifyWeeklyThresholdType: ($event: any) => {
                        $.quotaNotifyState.weekly.thresholdType = $event
                      },
                      onUpdateQuotaNotifyTotalEnabled: ($event: any) => {
                        $.quotaNotifyState.total.enabled = $event
                      },
                      onUpdateQuotaNotifyTotalThreshold: ($event: any) => {
                        $.quotaNotifyState.total.threshold = $event
                      },
                      onUpdateQuotaNotifyTotalThresholdType: ($event: any) => {
                        $.quotaNotifyState.total.thresholdType = $event
                      },
                    })}
                  />
                }
              </div>
            ) : ctx.props.account?.type === 'apikey' || ctx.props.account?.type === 'bedrock' ? (
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-44">
                    {
                      <h3 className="components-account-edit-account-modal__heading input-label">
                        {ui.text($.t('admin.accounts.quotaControl.title'))}
                      </h3>
                    }
                    {
                      <p className="components-account-edit-account-modal__description-4">
                        {ui.text($.t('admin.accounts.quotaLimitHint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <QuotaLimitCard
                    {...ui.props({
                      totalLimit: $.editQuotaLimit,
                      dailyLimit: $.editQuotaDailyLimit,
                      weeklyLimit: $.editQuotaWeeklyLimit,
                      dailyResetMode: $.editDailyResetMode,
                      dailyResetHour: $.editDailyResetHour,
                      weeklyResetMode: $.editWeeklyResetMode,
                      weeklyResetDay: $.editWeeklyResetDay,
                      weeklyResetHour: $.editWeeklyResetHour,
                      resetTimezone: $.editResetTimezone,
                      quotaNotifyGlobalEnabled: $.quotaNotifyGlobalEnabled,
                      quotaNotifyDailyEnabled: $.quotaNotifyState.daily.enabled,
                      quotaNotifyDailyThreshold: $.quotaNotifyState.daily.threshold,
                      quotaNotifyDailyThresholdType: $.quotaNotifyState.daily.thresholdType,
                      quotaNotifyWeeklyEnabled: $.quotaNotifyState.weekly.enabled,
                      quotaNotifyWeeklyThreshold: $.quotaNotifyState.weekly.threshold,
                      quotaNotifyWeeklyThresholdType: $.quotaNotifyState.weekly.thresholdType,
                      quotaNotifyTotalEnabled: $.quotaNotifyState.total.enabled,
                      quotaNotifyTotalThreshold: $.quotaNotifyState.total.threshold,
                      quotaNotifyTotalThresholdType: $.quotaNotifyState.total.thresholdType,
                      onUpdateTotalLimit: ($event: any) => {
                        $.editQuotaLimit = $event
                      },
                      onUpdateDailyLimit: ($event: any) => {
                        $.editQuotaDailyLimit = $event
                      },
                      onUpdateWeeklyLimit: ($event: any) => {
                        $.editQuotaWeeklyLimit = $event
                      },
                      onUpdateDailyResetMode: ($event: any) => {
                        $.editDailyResetMode = $event
                      },
                      onUpdateDailyResetHour: ($event: any) => {
                        $.editDailyResetHour = $event
                      },
                      onUpdateWeeklyResetMode: ($event: any) => {
                        $.editWeeklyResetMode = $event
                      },
                      onUpdateWeeklyResetDay: ($event: any) => {
                        $.editWeeklyResetDay = $event
                      },
                      onUpdateWeeklyResetHour: ($event: any) => {
                        $.editWeeklyResetHour = $event
                      },
                      onUpdateResetTimezone: ($event: any) => {
                        $.editResetTimezone = $event
                      },
                      onUpdateQuotaNotifyDailyEnabled: ($event: any) => {
                        $.quotaNotifyState.daily.enabled = $event
                      },
                      onUpdateQuotaNotifyDailyThreshold: ($event: any) => {
                        $.quotaNotifyState.daily.threshold = $event
                      },
                      onUpdateQuotaNotifyDailyThresholdType: ($event: any) => {
                        $.quotaNotifyState.daily.thresholdType = $event
                      },
                      onUpdateQuotaNotifyWeeklyEnabled: ($event: any) => {
                        $.quotaNotifyState.weekly.enabled = $event
                      },
                      onUpdateQuotaNotifyWeeklyThreshold: ($event: any) => {
                        $.quotaNotifyState.weekly.threshold = $event
                      },
                      onUpdateQuotaNotifyWeeklyThresholdType: ($event: any) => {
                        $.quotaNotifyState.weekly.thresholdType = $event
                      },
                      onUpdateQuotaNotifyTotalEnabled: ($event: any) => {
                        $.quotaNotifyState.total.enabled = $event
                      },
                      onUpdateQuotaNotifyTotalThreshold: ($event: any) => {
                        $.quotaNotifyState.total.threshold = $event
                      },
                      onUpdateQuotaNotifyTotalThresholdType: ($event: any) => {
                        $.quotaNotifyState.total.thresholdType = $event
                      },
                    })}
                  />
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            ctx.props.account.type === 'oauth' &&
            !$.isSparkShadow ? (
              <OpenAIResetCreditFields
                {...ui.props({
                  modelValue: $.resetOptions,
                  onUpdateModelValue: ($next: any) => {
                    $.resetOptions = $next
                  },
                })}
              />
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            ctx.props.account.type === 'apikey' &&
            $.isCustomOpenAIBaseUrl($.editBaseUrl) ? (
              <div>
                {
                  <label className="flex items-center gap-2">
                    {
                      <Toggle
                        {...ui.props({
                          modelValue: $.ignoreDefaultTier,
                          onUpdateModelValue: ($next: any) => {
                            $.ignoreDefaultTier = $next
                          },
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.accounts.openai.ignoreDefaultTier'))}
                  </label>
                }
                {
                  <p className="mt-1 text-sm text-muted-foreground">
                    {ui.text($.t('admin.accounts.openai.ignoreDefaultTierDesc'))}
                  </p>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            !$.isSparkShadow &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.longContextBilling'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.longContextBillingDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <button
                        {...ui.dom({
                          type: 'button',
                          'data-testid': 'openai-long-context-billing-toggle',
                          role: 'switch',
                          'aria-checked': $.openAILongContextBillingEnabled,
                          onClick: () => {
                            $.openAILongContextBillingEnabled = !$.openAILongContextBillingEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.openAILongContextBillingEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.openAILongContextBillingEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </button>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' || ctx.props.account?.type === 'setup-token') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnly'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.codexCLIOnlyEnabled = !$.codexCLIOnlyEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.codexCLIOnlyEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.codexCLIOnlyEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
                {$.codexCLIOnlyEnabled ? (
                  <div className="components-account-edit-account-modal__panel-45">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServer'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServerDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.codexCLIOnlyAppServerEnabled = !$.codexCLIOnlyAppServerEnabled
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.codexCLIOnlyAppServerEnabled
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.codexCLIOnlyAppServerEnabled
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                ) : null}
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div className="components-account-edit-account-modal__panel-17">
                        {
                          <label
                            className="components-account-edit-account-modal__label input-label"
                            htmlFor="edit-strict-mode-toggle"
                          >
                            {ui.text($.t('admin.accounts.openai.strictMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.strictModeDesc'))}
                          </p>
                        }
                        {!$.strictMode && ctx.props.account.extra?.request_integrity_mode === 'observe' ? (
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.strictModeObserve'))}
                          </p>
                        ) : null}
                      </div>
                    }
                    {
                      <Toggle
                        {...ui.props({
                          id: 'edit-strict-mode-toggle',
                          'aria-label': $.t('admin.accounts.openai.strictMode'),
                          modelValue: $.strictMode,
                          onUpdateModelValue: ($next: any) => {
                            $.strictMode = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' && ctx.props.account?.type === 'oauth' ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div className="components-account-edit-account-modal__panel-17">
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexFingerprintMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.codexFingerprintModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-46">
                        {
                          <Select
                            {...ui.props({
                              'data-testid': 'edit-codex-fingerprint-mode-select',
                              options: $.codexFingerprintModeOptions,
                              disabled: $.protectionManaged,
                              modelValue: $.codexFingerprintMode,
                              onUpdateModelValue: ($next: any) => {
                                $.codexFingerprintMode = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            ctx.props.account?.type === 'oauth' &&
            !$.isSparkShadow ? (
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div className="components-account-edit-account-modal__panel-16">
                    {
                      <div className="components-account-edit-account-modal__panel-17">
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.planType'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.planTypeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-47">
                        {
                          <Select
                            {...ui.props({
                              options: $.planTypeOptions,
                              modelValue: $.editPlanType,
                              onUpdateModelValue: ($next: any) => {
                                $.editPlanType = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'openai' &&
            (ctx.props.account?.type === 'oauth' ||
              ctx.props.account?.type === 'setup-token' ||
              ctx.props.account?.type === 'apikey') ? (
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.compactMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.openai.compactModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-edit-account-modal__panel-48">
                        {
                          <Select
                            {...ui.props({
                              options: $.openAICompactModeOptions,
                              modelValue: $.openAICompactMode,
                              onUpdateModelValue: ($next: any) => {
                                $.openAICompactMode = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-41">
                    {
                      <span className="components-account-edit-account-modal__text-9">
                        {ui.text($.t($.openAICompactStatusKey))}
                      </span>
                    }
                    {ctx.props.account?.extra?.openai_compact_checked_at ? (
                      <span className="components-account-edit-account-modal__text-11">
                        {ui.text($.t('admin.accounts.openai.compactLastChecked'))}
                        {': '}
                        {ui.text(
                          $.formatDateTime(
                            new Date(String(ctx.props.account.extra.openai_compact_checked_at)),
                          ),
                        )}
                      </span>
                    ) : null}
                  </div>
                }
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.openai.compactModelMapping'))}
                      </label>
                    }
                    {
                      <p className="input-hint">
                        {ui.text($.t('admin.accounts.openai.compactModelMappingDesc'))}
                      </p>
                    }
                    {$.openAICompactModelMappings.length > 0 ? (
                      <div className="components-account-edit-account-modal__panel-7">
                        {ui.list($.openAICompactModelMappings, (mapping, index) => (
                          <div
                            key={$.getOpenAICompactModelMappingKey(mapping)}
                            className="components-account-edit-account-modal__panel-8"
                          >
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-edit-account-modal__field-2 input',
                                    placeholder: $.t('admin.accounts.fromModel'),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    mapping.from,
                                    ($next: any) => {
                                      mapping.from = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {<span className="components-account-edit-account-modal__text-4">{'→'}</span>}
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-edit-account-modal__field-2 input',
                                    placeholder: $.t('admin.accounts.toModel'),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    mapping.to,
                                    ($next: any) => {
                                      mapping.to = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.removeOpenAICompactModelMapping(index)
                                  },
                                  className: 'components-account-edit-account-modal__action-5',
                                })}
                              >
                                {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                              </LiquidButton>
                            }
                          </div>
                        ))}
                      </div>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          type: 'button',
                          onClick: $.addOpenAICompactModelMapping,
                          className: 'components-account-edit-account-modal__action-6 btn btn-secondary',
                        })}
                      >
                        {' + '}
                        {ui.text($.t('admin.accounts.addMapping'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {
              <div>
                {
                  <div className="components-account-edit-account-modal__panel-27">
                    {
                      <div>
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.autoPauseOnExpired'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.autoPauseOnExpiredDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.autoPauseOnExpired = !$.autoPauseOnExpired
                          },
                          className: [
                            'components-account-edit-account-modal__action-20',
                            $.autoPauseOnExpired
                              ? 'components-account-edit-account-modal__action-21'
                              : 'components-account-edit-account-modal__action-22',
                          ],
                        })}
                      >
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'components-account-edit-account-modal__text-16',
                                $.autoPauseOnExpired
                                  ? 'toggle-thumb--on'
                                  : 'components-account-edit-account-modal__text-17',
                              ],
                            })}
                          />
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
            {ctx.props.account?.platform === 'openai' ? (
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-18">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.autoPause5hDisabled'))}
                          </label>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.autoPause5hDisabled = !$.autoPause5hDisabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.autoPause5hDisabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                              'data-testid': 'auto-pause-5h-disabled',
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.autoPause5hDisabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.autoPauseDisabledHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.autoPause5hThreshold'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '0',
                            max: '100',
                            step: '0.1',
                            className: 'input',
                            disabled: $.autoPause5hDisabled,
                            'data-testid': 'auto-pause-5h-threshold',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.autoPause5hThreshold,
                            ($next: any) => {
                              $.autoPause5hThreshold = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.autoPauseThresholdHint'))}</p>}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-18">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <label className="components-account-edit-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.autoPause7dDisabled'))}
                          </label>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.autoPause7dDisabled = !$.autoPause7dDisabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.autoPause7dDisabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                              'data-testid': 'auto-pause-7d-disabled',
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.autoPause7dDisabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.autoPauseDisabledHint'))}</p>}
                  </div>
                }
                {
                  <div>
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.autoPause7dThreshold'))}
                      </label>
                    }
                    {
                      <input
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '0',
                            max: '100',
                            step: '0.1',
                            className: 'input',
                            disabled: $.autoPause7dDisabled,
                            'data-testid': 'auto-pause-7d-threshold',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.autoPause7dThreshold,
                            ($next: any) => {
                              $.autoPause7dThreshold = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.autoPauseThresholdHint'))}</p>}
                  </div>
                }
              </div>
            ) : null}
            {ctx.props.account?.platform === 'anthropic' &&
            (ctx.props.account?.type === 'oauth' || ctx.props.account?.type === 'setup-token') ? (
              <div className="components-account-edit-account-modal__panel-22">
                {
                  <div className="components-account-edit-account-modal__panel-44">
                    {
                      <h3 className="components-account-edit-account-modal__heading input-label">
                        {ui.text($.t('admin.accounts.quotaControl.title'))}
                      </h3>
                    }
                    {
                      <p className="components-account-edit-account-modal__description-4">
                        {ui.text($.t('admin.accounts.quotaControl.hint'))}
                      </p>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.windowCostEnabled = !$.windowCostEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.windowCostEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.windowCostEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.windowCostEnabled ? (
                      <div className="components-account-edit-account-modal__panel-50">
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.limit'))}
                              </label>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-51">
                                {
                                  <span className="components-account-edit-account-modal__text-12">
                                    {'$'}
                                  </span>
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'number',
                                        min: '0',
                                        step: '1',
                                        className: 'components-account-edit-account-modal__field-8 input',
                                        placeholder: $.t(
                                          'admin.accounts.quotaControl.windowCost.limitPlaceholder',
                                        ),
                                      },
                                      ui.control(
                                        'input',
                                        'number',
                                        $.windowCostLimit,
                                        ($next: any) => {
                                          $.windowCostLimit = $next
                                        },
                                        ['number'],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                              </div>
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.limitHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.stickyReserve'))}
                              </label>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-51">
                                {
                                  <span className="components-account-edit-account-modal__text-12">
                                    {'$'}
                                  </span>
                                }
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'number',
                                        min: '0',
                                        step: '1',
                                        className: 'components-account-edit-account-modal__field-8 input',
                                        placeholder: $.t(
                                          'admin.accounts.quotaControl.windowCost.stickyReservePlaceholder',
                                        ),
                                      },
                                      ui.control(
                                        'input',
                                        'number',
                                        $.windowCostStickyReserve,
                                        ($next: any) => {
                                          $.windowCostStickyReserve = $next
                                        },
                                        ['number'],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                              </div>
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.windowCost.stickyReserveHint'))}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.sessionLimitEnabled = !$.sessionLimitEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.sessionLimitEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.sessionLimitEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.sessionLimitEnabled ? (
                      <div className="components-account-edit-account-modal__panel-50">
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.maxSessions'))}
                              </label>
                            }
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'number',
                                    min: '1',
                                    step: '1',
                                    className: 'input',
                                    placeholder: $.t(
                                      'admin.accounts.quotaControl.sessionLimit.maxSessionsPlaceholder',
                                    ),
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    $.maxSessions,
                                    ($next: any) => {
                                      $.maxSessions = $next
                                    },
                                    ['number'],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.maxSessionsHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.idleTimeout'))}
                              </label>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-51">
                                {
                                  <input
                                    {...ui.dom(
                                      {
                                        type: 'number',
                                        min: '1',
                                        step: '1',
                                        className: 'components-account-edit-account-modal__field-9 input',
                                        placeholder: $.t(
                                          'admin.accounts.quotaControl.sessionLimit.idleTimeoutPlaceholder',
                                        ),
                                      },
                                      ui.control(
                                        'input',
                                        'number',
                                        $.sessionIdleTimeout,
                                        ($next: any) => {
                                          $.sessionIdleTimeout = $next
                                        },
                                        ['number'],
                                        undefined,
                                      ),
                                    )}
                                  />
                                }
                                {
                                  <span className="components-account-edit-account-modal__text-13">
                                    {ui.text($.t('common.minutes'))}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.sessionLimit.idleTimeoutHint'))}
                              </p>
                            }
                          </div>
                        }
                      </div>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-10">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.rpmLimitEnabled = !$.rpmLimitEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.rpmLimitEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.rpmLimitEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.rpmLimitEnabled ? (
                      <div className="components-account-edit-account-modal__panel">
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.baseRpm'))}
                              </label>
                            }
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'number',
                                    min: '1',
                                    max: '1000',
                                    step: '1',
                                    className: 'input',
                                    placeholder: $.t(
                                      'admin.accounts.quotaControl.rpmLimit.baseRpmPlaceholder',
                                    ),
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    $.baseRpm,
                                    ($next: any) => {
                                      $.baseRpm = $next
                                    },
                                    ['number'],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.baseRpmHint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.strategy'))}
                              </label>
                            }
                            {
                              <div className="components-account-edit-account-modal__panel-52">
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.rpmStrategy = 'tiered'
                                      },
                                      className: [
                                        'components-account-edit-account-modal__action-27',
                                        $.rpmStrategy === 'tiered'
                                          ? 'components-account-edit-account-modal__action-16'
                                          : 'components-account-edit-account-modal__action-17',
                                      ],
                                    })}
                                  >
                                    {
                                      <div className="components-account-edit-account-modal__panel-53">
                                        {
                                          <div>
                                            {ui.text(
                                              $.t('admin.accounts.quotaControl.rpmLimit.strategyTiered'),
                                            )}
                                          </div>
                                        }
                                        {
                                          <div className="components-account-edit-account-modal__panel-54">
                                            {ui.text(
                                              $.t('admin.accounts.quotaControl.rpmLimit.strategyTieredHint'),
                                            )}
                                          </div>
                                        }
                                      </div>
                                    }
                                  </LiquidButton>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.rpmStrategy = 'sticky_exempt'
                                      },
                                      className: [
                                        'components-account-edit-account-modal__action-27',
                                        $.rpmStrategy === 'sticky_exempt'
                                          ? 'components-account-edit-account-modal__action-16'
                                          : 'components-account-edit-account-modal__action-17',
                                      ],
                                    })}
                                  >
                                    {
                                      <div className="components-account-edit-account-modal__panel-53">
                                        {
                                          <div>
                                            {ui.text(
                                              $.t(
                                                'admin.accounts.quotaControl.rpmLimit.strategyStickyExempt',
                                              ),
                                            )}
                                          </div>
                                        }
                                        {
                                          <div className="components-account-edit-account-modal__panel-54">
                                            {ui.text(
                                              $.t(
                                                'admin.accounts.quotaControl.rpmLimit.strategyStickyExemptHint',
                                              ),
                                            )}
                                          </div>
                                        }
                                      </div>
                                    }
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        }
                        {$.rpmStrategy === 'tiered' ? (
                          <div>
                            {
                              <label className="input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.stickyBuffer'))}
                              </label>
                            }
                            {
                              <input
                                {...ui.dom(
                                  {
                                    type: 'number',
                                    min: '1',
                                    step: '1',
                                    className: 'input',
                                    placeholder: $.t(
                                      'admin.accounts.quotaControl.rpmLimit.stickyBufferPlaceholder',
                                    ),
                                  },
                                  ui.control(
                                    'input',
                                    'number',
                                    $.rpmStickyBuffer,
                                    ($next: any) => {
                                      $.rpmStickyBuffer = $next
                                    },
                                    ['number'],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                            {
                              <p className="input-hint">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.stickyBufferHint'))}
                              </p>
                            }
                          </div>
                        ) : null}
                      </div>
                    ) : null}
                    {
                      <div className="components-account-edit-account-modal__panel-55">
                        {
                          <label className="input-label">
                            {ui.text($.t('admin.accounts.quotaControl.rpmLimit.userMsgQueue'))}
                          </label>
                        }
                        {
                          <p className="components-account-edit-account-modal__description-10">
                            {ui.text($.t('admin.accounts.quotaControl.rpmLimit.userMsgQueueHint'))}
                          </p>
                        }
                        {
                          <div className="components-account-edit-account-modal__panel-56">
                            {ui.list($.umqModeOptions, (opt) => (
                              <LiquidButton
                                key={opt.value}
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  onClick: () => {
                                    $.userMsgQueueMode = opt.value
                                  },
                                  className: [
                                    'components-account-edit-account-modal__action-28',
                                    $.userMsgQueueMode === opt.value
                                      ? 'components-account-edit-account-modal__action-29'
                                      : 'components-account-edit-account-modal__action-30',
                                  ],
                                })}
                              >
                                {ui.text(opt.label)}
                              </LiquidButton>
                            ))}
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.tlsFingerprint.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.tlsFingerprint.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              disabled: $.protectionManaged,
                              onClick: () => {
                                $.tlsFingerprintEnabled = !$.tlsFingerprintEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.tlsFingerprintEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.tlsFingerprintEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.tlsFingerprintEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <Select
                            {...ui.props({
                              disabled: $.protectionManaged,
                              options: [
                                {
                                  value: null,
                                  label: $.t('admin.accounts.quotaControl.tlsFingerprint.defaultProfile'),
                                },
                                ...($.tlsFingerprintProfiles.length
                                  ? [
                                      {
                                        value: 'random',
                                        label: $.t(
                                          'admin.accounts.quotaControl.tlsFingerprint.randomProfile',
                                        ),
                                      },
                                    ]
                                  : []),
                                ...$.tlsFingerprintProfiles.map((p) => ({
                                  value: p.id,
                                  label: p.name,
                                })),
                              ],
                              modelValue: $.tlsFingerprintProfileId,
                              onUpdateModelValue: ($next: any) => {
                                $.tlsFingerprintProfileId = $next
                              },
                            })}
                          />
                        }
                      </div>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.sessionIdMasking.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.sessionIdMasking.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.sessionIdMaskingEnabled = !$.sessionIdMaskingEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.sessionIdMaskingEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.sessionIdMaskingEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.cacheTTLOverride.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.cacheTTLOverride.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.cacheTTLOverrideEnabled = !$.cacheTTLOverrideEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.cacheTTLOverrideEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.cacheTTLOverrideEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.cacheTTLOverrideEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <label className="components-account-edit-account-modal__label-5 input-label">
                            {ui.text($.t('admin.accounts.quotaControl.cacheTTLOverride.target'))}
                          </label>
                        }
                        {
                          <Select
                            {...ui.props({
                              className: 'components-account-edit-account-modal__field-10',
                              options: [
                                {
                                  value: '5m',
                                  label: '5m',
                                },
                                {
                                  value: '1h',
                                  label: '1h',
                                },
                              ],
                              modelValue: $.cacheTTLOverrideTarget,
                              onUpdateModelValue: ($next: any) => {
                                $.cacheTTLOverrideTarget = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-edit-account-modal__description-4">
                            {ui.text($.t('admin.accounts.quotaControl.cacheTTLOverride.targetHint'))}
                          </p>
                        }
                      </div>
                    ) : null}
                  </div>
                }
                {
                  <div className="components-account-edit-account-modal__panel-49">
                    {
                      <div className="components-account-edit-account-modal__panel-27">
                        {
                          <div>
                            {
                              <label className="components-account-edit-account-modal__label input-label">
                                {ui.text($.t('admin.accounts.quotaControl.customBaseUrl.label'))}
                              </label>
                            }
                            {
                              <p className="components-account-edit-account-modal__description-4">
                                {ui.text($.t('admin.accounts.quotaControl.customBaseUrl.hint'))}
                              </p>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.customBaseUrlEnabled = !$.customBaseUrlEnabled
                              },
                              className: [
                                'components-account-edit-account-modal__action-20',
                                $.customBaseUrlEnabled
                                  ? 'components-account-edit-account-modal__action-21'
                                  : 'components-account-edit-account-modal__action-22',
                              ],
                            })}
                          >
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-account-edit-account-modal__text-16',
                                    $.customBaseUrlEnabled
                                      ? 'toggle-thumb--on'
                                      : 'components-account-edit-account-modal__text-17',
                                  ],
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                      </div>
                    }
                    {$.customBaseUrlEnabled ? (
                      <div className="components-account-edit-account-modal__panel-12">
                        {
                          <input
                            {...ui.dom(
                              {
                                type: 'text',
                                className: 'input',
                                placeholder: $.t('admin.accounts.quotaControl.customBaseUrl.urlHint'),
                              },
                              ui.control(
                                'input',
                                'text',
                                $.customBaseUrl,
                                ($next: any) => {
                                  $.customBaseUrl = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                      </div>
                    ) : null}
                  </div>
                }
              </div>
            ) : null}
            {
              <div className="components-account-edit-account-modal__panel-3">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('common.status'))}</label>}
                    {
                      <Select
                        {...ui.props({
                          options: $.statusOptions,
                          modelValue: $.form.status,
                          onUpdateModelValue: ($next: any) => {
                            $.form.status = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
            {!$.authStore.isSimpleMode ? (
              <GroupSelector
                {...ui.props({
                  groups: $.selectableGroups,
                  platform: ctx.props.account?.platform,
                  'data-tour': 'account-form-groups',
                  modelValue: $.form.group_ids,
                  onUpdateModelValue: ($next: any) => {
                    $.form.group_ids = $next
                  },
                })}
              />
            ) : null}
          </form>
        ) : null}
      </BaseDialog>
    )
  },
)
