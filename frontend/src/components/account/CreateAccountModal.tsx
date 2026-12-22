import { LiquidButton, LiquidInput, LiquidSwitch, LiquidTextarea } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { ref, reactive, computed, watch } from '@/ui/state'
import AccountLoginFields from './AccountLoginFields'
import type { AccountLoginCredentials } from '@/api/admin/accountLogin'
import { parseAccountTotp } from '@/utils/accountTotp'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import {
  getPresetMappingsByPlatform,
  getModelsByPlatform,
  buildModelMappingObject,
  buildModelReasoningEffortsObject,
} from '@/composables/useModelWhitelist'
import { useAuthStore } from '@/stores/auth'
import { adminAPI } from '@/api/admin'
import { useQuotaNotifyState } from '@/composables/useQuotaNotifyState'
import { type AuthInputMethod } from '@/composables/useAccountOAuth'
import { useOpenAIOAuth } from '@/composables/useOpenAIOAuth'
import type {
  Proxy,
  AdminGroup,
  AccountPlatform,
  AccountType,
  CreateAccountRequest,
  CodexSessionImportMessage,
  OpenAICompactMode,
} from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import PlatformIcon from '@/components/common/PlatformIcon'
import { ACCOUNT_PLATFORMS } from '@/utils/accountPlatforms'
import Icon from '@/components/icons/Icon'
import {
  OPENAI_IMAGE_SIZE_TIERS,
  applyOpenAIImageSizeTiersToExtra,
  type OpenAIImageSizeTier,
} from './openaiImageSizeTiers'
import OpenAIResetCreditFields from './OpenAIResetCreditFields'
import { resetCreditExtra, resetCreditOptions } from './openaiResetCredit'
import OpenAIImageSizeTiersField from './OpenAIImageSizeTiersField'
import ProxySelector from '@/components/common/ProxySelector'
import ProxyAdBanner from '@/components/common/ProxyAdBanner'
import GroupSelector from '@/components/common/GroupSelector'
import ModelWhitelistSelector from '@/components/account/ModelWhitelistSelector'
import QuotaLimitCard from '@/components/account/QuotaLimitCard'
import UpstreamRequestIdHeaderField from '@/components/account/UpstreamRequestIdHeaderField'
import { formatDateTimeLocalInput, getBrowserTimeZone, parseDateTimeLocalInput } from '@/utils/format'
import { createStableObjectKeyResolver } from '@/utils/stableObjectKey'
import {
  OPENAI_WS_MODE_CTX_POOL,
  OPENAI_WS_MODE_OFF,
  OPENAI_WS_MODE_PASSTHROUGH,
  OPENAI_WS_MODE_HTTP_BRIDGE,
  isOpenAIWSModeEnabled,
  resolveOpenAIWSModeConcurrencyHintKey,
  type OpenAIWSMode,
} from '@/utils/openaiWsMode'
import OAuthAuthorizationFlow from './OAuthAuthorizationFlow'

import * as ui from '@/ui/view'

export default ui.view(
  'CreateAccountModal',
  ['show', 'proxies', 'groups'],
  ['onClose', 'onCreated', 'onConfigured'],
  ['show'],
  (ctx) => {
    // Type for exposed OAuthAuthorizationFlow component
    // Note: defineExpose automatically unwraps refs, so we use the unwrapped types
    interface OAuthFlowExposed {
      authCode: string
      oauthState: string
      projectId: string
      sessionKey: string
      refreshToken: string
      sessionToken: string
      codexSession: string
      codexPAT: string
      ssoCookie: string
      inputMethod: AuthInputMethod
      reset: () => void
    }

    const { t } = useI18n()
    const authStore = useAuthStore()
    const browserTimeZone = getBrowserTimeZone()

    const oauthStepTitle = computed(() => t('admin.accounts.oauth.openai.title'))

    // Platform-specific hints for API Key type
    // 上游请求标识：直接上游声明请求 ID 的响应头名，留空不记录。
    const upstreamRequestIdHeader = ref('')
    const withUpstreamRequestIdHeader = (
      extra?: Record<string, unknown>,
    ): Record<string, unknown> | undefined => {
      if (props.onConfigured) return extra
      const name = upstreamRequestIdHeader.value.trim()
      if (!name) return extra
      return { ...(extra || {}), upstream_request_id_header: name }
    }

    const baseUrlHint = computed(() => t('admin.accounts.openai.baseUrlHint'))
    const apiKeyHint = computed(() => t('admin.accounts.openai.apiKeyHint'))
    const apiKeyBaseUrlPlaceholder = 'https://api.openai.com'
    const apiKeyValuePlaceholder = 'sk-proj-...'

    interface Props {
      show: boolean
      proxies: Proxy[]
      groups: AdminGroup[]
      onConfigured?: (settings: CreateAccountRequest) => void
    }

    const props = ctx.inputs<Props>()
    const loginCredentials = ref<AccountLoginCredentials>({})
    const createAccountWithLogin = (payload: CreateAccountRequest) => {
      if (payload.type === 'apikey') return adminAPI.accounts.create(payload)
      if (loginCredentials.value.login_totp_secret?.trim()) {
        try {
          parseAccountTotp(loginCredentials.value.login_totp_secret)
        } catch {
          throw new Error(t('admin.accounts.loginInfo.invalidSecret'))
        }
      }
      return adminAPI.accounts.create({
        ...payload,
        credentials: { ...payload.credentials, ...loginCredentials.value },
      })
    }
    const emit = ctx.events<{
      close: []
      created: []
    }>()

    const appStore = useAppStore()

    const openaiOAuth = useOpenAIOAuth()
    const {
      authUrl: currentAuthUrl,
      sessionId: currentSessionId,
      loading: currentOAuthLoading,
      error: currentOAuthError,
    } = openaiOAuth

    // Refs
    const oauthFlowRef = ref<OAuthFlowExposed | null>(null)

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
    const step = ref(1)
    const submitting = ref(false)
    const accountCategory = ref<'oauth-based' | 'apikey'>('oauth-based') // UI selection for account category
    const apiKeyBaseUrl = ref('https://api.openai.com')
    const apiKeyValue = ref('')

    const upstreamModelsPreviewed = ref(false)
    const syncPreviewCredentials = computed(() => {
      if (!apiKeyValue.value) return undefined
      return {
        platform: form.platform,
        type: form.type,
        base_url: apiKeyBaseUrl.value || undefined,
        api_key: apiKeyValue.value,
        model_mapping: buildCurrentModelRestrictionMapping() || undefined,
      }
    })

    const editQuotaLimit = ref<number | null>(null)
    const editQuotaDailyLimit = ref<number | null>(null)
    const editQuotaWeeklyLimit = ref<number | null>(null)
    const editDailyResetMode = ref<'rolling' | 'fixed' | null>(null)
    const editDailyResetHour = ref<number | null>(null)
    const editWeeklyResetMode = ref<'rolling' | 'fixed' | null>(null)
    const editWeeklyResetDay = ref<number | null>(null)
    const editWeeklyResetHour = ref<number | null>(null)
    const editResetTimezone = ref<string | null>(null)
    const modelMappings = ref<ModelMapping[]>([])
    const openAICompactModelMappings = ref<ModelMapping[]>([])
    const modelRestrictionMode = ref<'whitelist' | 'mapping'>('whitelist')
    const allowedModels = ref<string[]>([])
    const autoPauseOnExpired = ref(true)
    const openaiPassthroughEnabled = ref(false)
    // OpenAI Codex namespace 工具摊平兼容开关（仅 OAuth），缺省关闭即原样保留
    const openaiFlattenNamespacesEnabled = ref(false)
    const resetOptions = ref(resetCreditOptions())
    const openAILongContextBillingEnabled = ref(false)
    const openAILongContextBillingTouched = ref(false)
    const openAICompactMode = ref<OpenAICompactMode>('auto')
    const openAIImageSizeTiers = ref<OpenAIImageSizeTier[]>([...OPENAI_IMAGE_SIZE_TIERS])
    const openaiOAuthResponsesWebSocketV2Mode = ref<OpenAIWSMode>(OPENAI_WS_MODE_OFF)
    const codexCLIOnlyEnabled = ref(false)
    const codexCLIOnlyAppServerEnabled = ref(false)
    type CodexFingerprintMode = 'off' | 'device' | 'session' | 'full'
    const codexFingerprintMode = ref<CodexFingerprintMode>('off')
    const codexFingerprintModeOptions = computed(() => [
      { value: 'off' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintOff') },
      { value: 'device' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintDevice') },
      { value: 'session' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintSession') },
      { value: 'full' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintFull') },
    ])
    const toggleOpenAILongContextBilling = () => {
      openAILongContextBillingEnabled.value = !openAILongContextBillingEnabled.value
      openAILongContextBillingTouched.value = true
    }
    const {
      globalEnabled: quotaNotifyGlobalEnabled,
      state: quotaNotifyState,
      loadGlobalState: loadQuotaNotifyGlobal,
      writeToExtra: writeQuotaNotifyToExtra,
    } = useQuotaNotifyState()

    function loadGlobalFeatureStates() {
      loadQuotaNotifyGlobal()
    }
    const tempUnschedEnabled = ref(false)
    const tempUnschedRules = ref<TempUnschedRuleForm[]>([])
    const getModelMappingKey = createStableObjectKeyResolver<ModelMapping>('create-model-mapping')
    const getOpenAICompactModelMappingKey = createStableObjectKeyResolver<ModelMapping>(
      'create-openai-compact-model-mapping',
    )
    const getTempUnschedRuleKey =
      createStableObjectKeyResolver<TempUnschedRuleForm>('create-temp-unsched-rule')
    const openAICompactModeOptions = computed(() => [
      { value: 'auto', label: t('admin.accounts.openai.compactModeAuto') },
      { value: 'force_on', label: t('admin.accounts.openai.compactModeForceOn') },
      { value: 'force_off', label: t('admin.accounts.openai.compactModeForceOff') },
    ])
    const buildOpenAICompactModelMapping = () =>
      props.onConfigured ? undefined : buildModelMappingObject('mapping', [], openAICompactModelMappings.value)

    const openAIWSModeOptions = computed(() => [
      { value: OPENAI_WS_MODE_OFF, label: t('admin.accounts.openai.wsModeOff') },
      { value: OPENAI_WS_MODE_CTX_POOL, label: t('admin.accounts.openai.wsModeCtxPool') },
      { value: OPENAI_WS_MODE_PASSTHROUGH, label: t('admin.accounts.openai.wsModePassthrough') },
      { value: OPENAI_WS_MODE_HTTP_BRIDGE, label: t('admin.accounts.openai.wsModeHttpBridge') },
    ])

    const openaiResponsesWebSocketV2Mode = openaiOAuthResponsesWebSocketV2Mode

    const openAIWSModeConcurrencyHintKey = computed(() =>
      resolveOpenAIWSModeConcurrencyHintKey(openaiResponsesWebSocketV2Mode.value),
    )

    const isOpenAIModelRestrictionDisabled = computed(
      () => !props.onConfigured && accountCategory.value === 'oauth-based' && form.platform === 'openai' && openaiPassthroughEnabled.value,
    )

    // Computed: current preset mappings based on platform
    const presetMappings = computed(() => getPresetMappingsByPlatform(form.platform))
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

    const form = reactive({
      name: '',
      notes: '',
      platform: 'openai' as AccountPlatform,
      type: 'oauth' as AccountType,
      credentials: {} as Record<string, unknown>,
      proxy_id: null as string | null,
      concurrency: 10,
      load_factor: null as number | null,
      priority: 1,
      rate_multiplier: 1,
      group_ids: [] as string[],
      expires_at: null as number | null,
    })

    const isOAuthFlow = computed(() => accountCategory.value === 'oauth-based')

    const isManualInputMethod = computed(() => {
      return oauthFlowRef.value?.inputMethod === 'manual'
    })

    const expiresAtInput = computed({
      get: () => formatDateTimeLocal(form.expires_at),
      set: (value: string) => {
        form.expires_at = parseDateTimeLocal(value)
      },
    })

    const canExchangeCode = computed(
      () => !!oauthFlowRef.value?.authCode?.trim() && !!currentSessionId.value && !currentOAuthLoading.value,
    )

    let configured = false
    // Watchers
    watch(
      () => props.show,
      (newVal) => {
        if (newVal) {
          if (props.onConfigured && configured) return
          loadGlobalFeatureStates()
          // Modal opened - fill related models
          allowedModels.value = [...getModelsByPlatform(form.platform)]
        } else if (!props.onConfigured || !configured) {
          resetForm()
        }
      },
    )

    watch(accountCategory, (category) => {
      form.type = category === 'oauth-based' ? 'oauth' : 'apikey'
    })

    watch([accountCategory, () => form.platform], ([category, platform]) => {
      if (platform === 'openai' && category !== 'oauth-based') {
        codexCLIOnlyEnabled.value = false
        codexCLIOnlyAppServerEnabled.value = false
      }
    })

    // Auto-fill related models when switching to whitelist mode or changing platform
    watch([modelRestrictionMode, () => form.platform], ([newMode]) => {
      if (newMode === 'whitelist') {
        allowedModels.value = [...getModelsByPlatform(form.platform)]
      }
    })

    // Model mapping helpers
    const addModelMapping = () => {
      modelMappings.value.push({ from: '', to: '' })
    }

    const addOpenAICompactModelMapping = () => {
      openAICompactModelMappings.value.push({ from: '', to: '' })
    }

    const removeOpenAICompactModelMapping = (index: number) => {
      openAICompactModelMappings.value.splice(index, 1)
    }

    const removeModelMapping = (index: number) => {
      modelMappings.value.splice(index, 1)
    }

    const buildCurrentModelRestrictionMapping = () => {
      const mode =
        allowedModels.value.length > 0 && modelMappings.value.length > 0
          ? 'combined'
          : modelRestrictionMode.value
      return buildModelMappingObject(mode, allowedModels.value, modelMappings.value)
    }

    const applyCurrentModelReasoningEfforts = (credentials: Record<string, unknown>) => {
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

    const addPresetMapping = (from: string, to: string) => {
      if (modelMappings.value.some((m) => m.from === from)) {
        appStore.showInfo(t('admin.accounts.mappingExists', { model: from }))
        return
      }
      modelMappings.value.push({ from, to })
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
      if (props.onConfigured) return true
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

    const splitTempUnschedKeywords = (value: string) => {
      return value
        .split(/[,;]/)
        .map((item) => item.trim())
        .filter((item) => item.length > 0)
    }

    const submitCreateAccount = async (payload: CreateAccountRequest) => {
      submitting.value = true
      try {
        if (payload.platform === 'openai') {
          applyCurrentModelReasoningEfforts(payload.credentials)
        }
        if (props.onConfigured) {
          saveConfiguration(payload)
          return
        }
        const account = await createAccountWithLogin(payload)
        if (payload.type === 'apikey' && upstreamModelsPreviewed.value) {
          try {
            await adminAPI.accounts.syncUpstreamModels(account.id)
          } catch {
            appStore.showWarning(t('admin.accounts.syncUpstreamModelsFailed'))
          }
        }
        appStore.showSuccess(t('admin.accounts.accountCreated'))
        emit('created')
        handleClose()
      } catch (error: any) {
        appStore.showError(
          error.response?.data?.message || error.response?.data?.detail || t('admin.accounts.failedToCreate'),
        )
      } finally {
        submitting.value = false
      }
    }

    // Methods
    const resetForm = () => {
      loginCredentials.value = {}
      step.value = 1
      form.name = ''
      form.notes = ''
      form.platform = 'openai'
      form.type = 'oauth'
      upstreamModelsPreviewed.value = false
      form.credentials = {}
      form.proxy_id = null
      form.concurrency = 10
      form.load_factor = null
      form.priority = 1
      form.rate_multiplier = 1
      form.group_ids = []
      form.expires_at = null
      accountCategory.value = 'oauth-based'
      apiKeyBaseUrl.value = 'https://api.openai.com'
      apiKeyValue.value = ''
      editQuotaLimit.value = null
      editQuotaDailyLimit.value = null
      editQuotaWeeklyLimit.value = null
      editDailyResetMode.value = null
      editDailyResetHour.value = null
      editWeeklyResetMode.value = null
      editWeeklyResetDay.value = null
      editWeeklyResetHour.value = null
      editResetTimezone.value = null
      modelMappings.value = []
      openAICompactModelMappings.value = []
      modelRestrictionMode.value = 'whitelist'
      allowedModels.value = [...getModelsByPlatform('openai')]

      upstreamRequestIdHeader.value = ''
      autoPauseOnExpired.value = true
      openaiPassthroughEnabled.value = false
      openaiFlattenNamespacesEnabled.value = false
      resetOptions.value = resetCreditOptions()
      openAILongContextBillingEnabled.value = false
      openAILongContextBillingTouched.value = false
      openAICompactMode.value = 'auto'
      openaiOAuthResponsesWebSocketV2Mode.value = OPENAI_WS_MODE_OFF
      codexCLIOnlyEnabled.value = false
      codexCLIOnlyAppServerEnabled.value = false
      codexFingerprintMode.value = 'off'
      tempUnschedEnabled.value = false
      tempUnschedRules.value = []
      openaiOAuth.resetState()
      oauthFlowRef.value?.reset()
    }

    const handleClose = () => {
      emit('close')
    }

    const buildOpenAIExtra = (base?: Record<string, unknown>): Record<string, unknown> | undefined => {
      if (form.platform !== 'openai') {
        return base
      }

      const extra: Record<string, unknown> = { ...(base || {}) }
      if (!props.onConfigured && accountCategory.value === 'oauth-based') {
        extra.openai_oauth_responses_websockets_v2_mode = openaiOAuthResponsesWebSocketV2Mode.value
        extra.openai_oauth_responses_websockets_v2_enabled = isOpenAIWSModeEnabled(
          openaiOAuthResponsesWebSocketV2Mode.value,
        )
        // 清理兼容旧键，统一改用分类型开关。
        delete extra.responses_websockets_v2_enabled
        delete extra.openai_ws_enabled
        if (openaiPassthroughEnabled.value) {
          extra.openai_passthrough = true
        } else {
          delete extra.openai_passthrough
          delete extra.openai_oauth_passthrough
        }
        extra.openai_long_context_billing_enabled = openAILongContextBillingEnabled.value

        if (codexCLIOnlyEnabled.value) {
          extra.codex_cli_only = true
        } else {
          delete extra.codex_cli_only
        }
        delete extra.codex_cli_only_allowed_clients
        if (
          codexCLIOnlyEnabled.value &&
          codexCLIOnlyAppServerEnabled.value
        ) {
          extra.codex_cli_only_allow_app_server = true
        } else {
          delete extra.codex_cli_only_allow_app_server
        }
        // 收敛是显式 opt-in：off 即默认值，不落键；device/session/full 必须显式写入，
        // 否则管理员的选择会被当成默认而丢失（#5610）。
        if (codexFingerprintMode.value !== 'off') {
          extra.codex_fingerprint_mode = codexFingerprintMode.value
        } else {
          delete extra.codex_fingerprint_mode
        }
        if (openAICompactMode.value !== 'auto') {
          extra.openai_compact_mode = openAICompactMode.value
        } else {
          delete extra.openai_compact_mode
        }
          applyOpenAIImageSizeTiersToExtra(extra, openAIImageSizeTiers.value)
        }
      // 缺省即保留 namespace，不写空值，避免 extra 里堆积默认项
      if (form.type === 'oauth' && openaiFlattenNamespacesEnabled.value) {
        extra.openai_responses_flatten_namespaces = true
      } else {
        delete extra.openai_responses_flatten_namespaces
      }
      if (accountCategory.value === 'oauth-based' && form.type === 'oauth' && resetOptions.value.enabled)
        Object.assign(extra, resetCreditExtra(resetOptions.value))
      return Object.keys(extra).length > 0 ? extra : undefined
    }

    const buildOpenAICodexImportExtra = (): Record<string, unknown> | undefined => {
      const extra = buildOpenAIExtra()
      if (!extra) {
        return undefined
      }
      if (!openAILongContextBillingTouched.value) {
        delete extra.openai_long_context_billing_enabled
      }
      return Object.keys(extra).length > 0 ? extra : undefined
    }

    const doCreateAccount = async (payload: CreateAccountRequest) => {
      await submitCreateAccount(payload)
    }

    const saveConfiguration = (payload: CreateAccountRequest) => {
      // Snapshot the validated form. Editing the next draft must not change a queued batch.
      const snapshot: CreateAccountRequest = JSON.parse(JSON.stringify(payload))
      delete snapshot.credentials.api_key
      configured = true
      props.onConfigured?.(snapshot)
      handleClose()
    }

    const handleSubmit = async () => {
      if (isOAuthFlow.value && loginCredentials.value.login_totp_secret?.trim()) {
        try {
          parseAccountTotp(loginCredentials.value.login_totp_secret)
        } catch {
          appStore.showError(t('admin.accounts.loginInfo.invalidSecret'))
          return
        }
      }
      // For OAuth-based type, handle OAuth flow (goes to step 2)
      if (isOAuthFlow.value) {
        if (props.onConfigured) {
          const credentials = buildOpenAICodexImportCredentialExtras()
          if (!credentials) return
          saveConfiguration({
            ...form,
            type: 'oauth',
            credentials,
            extra: buildOpenAIExtra(),
          })
          return
        }
        if (!form.name.trim()) {
          appStore.showError(t('admin.accounts.pleaseEnterAccountName'))
          return
        }
        step.value = 2
        return
      }

      // For apikey type, create directly
      if (!props.onConfigured && !apiKeyValue.value.trim()) {
        appStore.showError(t('admin.accounts.pleaseEnterApiKey'))
        return
      }

      const defaultBaseUrl = apiKeyBaseUrlPlaceholder
      // Build credentials with optional model mapping
      const credentials: Record<string, unknown> = {
        base_url: apiKeyBaseUrl.value.trim() || defaultBaseUrl,
        api_key: apiKeyValue.value.trim(),
      }

      const modelMapping = buildCurrentModelRestrictionMapping()
      if (modelMapping) credentials.model_mapping = modelMapping
      form.credentials = credentials
      const extra = buildOpenAIExtra() ?? {}
      if (editQuotaLimit.value != null && editQuotaLimit.value > 0) {
        extra.quota_limit = editQuotaLimit.value
      }
      if (editQuotaDailyLimit.value != null && editQuotaDailyLimit.value > 0) {
        extra.quota_daily_limit = editQuotaDailyLimit.value
      }
      if (editQuotaWeeklyLimit.value != null && editQuotaWeeklyLimit.value > 0) {
        extra.quota_weekly_limit = editQuotaWeeklyLimit.value
      }
      // Quota reset mode config
      if (editDailyResetMode.value === 'fixed') {
        extra.quota_daily_reset_mode = 'fixed'
        extra.quota_daily_reset_hour = editDailyResetHour.value ?? 0
      }
      if (editWeeklyResetMode.value === 'fixed') {
        extra.quota_weekly_reset_mode = 'fixed'
        extra.quota_weekly_reset_day = editWeeklyResetDay.value ?? 1
        extra.quota_weekly_reset_hour = editWeeklyResetHour.value ?? 0
      }
      if (editDailyResetMode.value === 'fixed' || editWeeklyResetMode.value === 'fixed') {
        extra.quota_reset_timezone = editResetTimezone.value || 'UTC'
      }
      // Quota notify config
      writeQuotaNotifyToExtra(extra, 'create')

      await doCreateAccount({
        ...form,
        group_ids: form.group_ids,
        extra: withUpstreamRequestIdHeader(extra),
      })
    }

    const goBackToBasicInfo = () => {
      step.value = 1
      openaiOAuth.resetState()
      oauthFlowRef.value?.reset()
    }

    const handleGenerateUrl = () => openaiOAuth.generateAuthUrl(form.proxy_id)

    const formatDateTimeLocal = formatDateTimeLocalInput
    const parseDateTimeLocal = parseDateTimeLocalInput

    // OpenAI OAuth 授权码兑换
    const handleOpenAIExchange = async (authCode: string) => {
      const oauthClient = openaiOAuth
      if (!authCode.trim() || !oauthClient.sessionId.value) return

      oauthClient.loading.value = true
      oauthClient.error.value = ''

      try {
        const stateToUse = (oauthFlowRef.value?.oauthState || oauthClient.oauthState.value || '').trim()
        if (!stateToUse) {
          oauthClient.error.value = t('admin.accounts.oauth.authFailed')
          appStore.showError(oauthClient.error.value)
          return
        }

        const tokenInfo = await oauthClient.exchangeAuthCode(
          authCode.trim(),
          oauthClient.sessionId.value,
          stateToUse,
          form.proxy_id,
        )
        if (!tokenInfo) return

        const credentials = oauthClient.buildCredentials(tokenInfo)
        const oauthExtra = oauthClient.buildExtraInfo(tokenInfo) as Record<string, unknown> | undefined
        const extra = buildOpenAIExtra(oauthExtra)
        const shouldCreateOpenAI = form.platform === 'openai'

        // Add model mapping for OpenAI OAuth accounts（透传模式下不应用）
        if (shouldCreateOpenAI && !isOpenAIModelRestrictionDisabled.value) {
          const modelMapping = buildCurrentModelRestrictionMapping()
          if (modelMapping) {
            credentials.model_mapping = modelMapping
          }
        }
        if (shouldCreateOpenAI) {
          const compactModelMapping = buildOpenAICompactModelMapping()
          if (compactModelMapping) {
            credentials.compact_model_mapping = compactModelMapping
          }
        }

        // 应用临时不可调度配置
        if (!applyTempUnschedConfig(credentials)) {
          return
        }

        if (shouldCreateOpenAI) {
          applyCurrentModelReasoningEfforts(credentials)
          await createAccountWithLogin({
            name: form.name,
            notes: form.notes,
            platform: 'openai',
            type: 'oauth',
            credentials,
            extra: withUpstreamRequestIdHeader(extra),
            proxy_id: form.proxy_id,
            concurrency: form.concurrency,
            load_factor: form.load_factor ?? undefined,
            priority: form.priority,
            rate_multiplier: form.rate_multiplier,
            group_ids: form.group_ids,
            expires_at: form.expires_at,
            auto_pause_on_expired: autoPauseOnExpired.value,
          })
          appStore.showSuccess(t('admin.accounts.accountCreated'))
        }

        emit('created')
        handleClose()
      } catch (error: any) {
        oauthClient.error.value = error.response?.data?.detail || t('admin.accounts.oauth.authFailed')
        appStore.showError(oauthClient.error.value)
      } finally {
        oauthClient.loading.value = false
      }
    }

    // OpenAI 手动 RT 批量验证和创建
    // OpenAI Mobile RT client_id
    const OPENAI_MOBILE_RT_CLIENT_ID = 'app_LlGpXReQgckcGGUo2JrYvtJK'

    const buildOpenAICodexImportCredentialExtras = (): Record<string, unknown> | null => {
      const credentials: Record<string, unknown> = { ...loginCredentials.value }
      if (!isOpenAIModelRestrictionDisabled.value) {
        const modelMapping = buildCurrentModelRestrictionMapping()
        if (modelMapping) {
          credentials.model_mapping = modelMapping
        }
      }

      const compactModelMapping = buildOpenAICompactModelMapping()
      if (compactModelMapping) {
        credentials.compact_model_mapping = compactModelMapping
      }
      applyCurrentModelReasoningEfforts(credentials)

      if (!applyTempUnschedConfig(credentials)) {
        return null
      }
      return credentials
    }

    const formatCodexImportMessages = (messages?: CodexSessionImportMessage[]) => {
      return (messages || [])
        .map((item) => {
          const name = item.name ? ` ${item.name}` : ''
          return `#${item.index}${name}: ${item.message}`
        })
        .join('\n')
    }

    const isAgentIdentityImportContent = (content: string) => {
      const isAgentIdentityValue = (value: unknown): boolean => {
        if (Array.isArray(value)) return value.length > 0 && value.every(isAgentIdentityValue)
        if (!value || typeof value !== 'object') return false
        const record = value as Record<string, unknown>
        const authMode = record.auth_mode ?? record.authMode
        const agentIdentity = record.agent_identity ?? record.agentIdentity
        return (
          (typeof authMode === 'string' && authMode.toLowerCase() === 'agentidentity') ||
          (!!agentIdentity && typeof agentIdentity === 'object')
        )
      }

      try {
        return isAgentIdentityValue(JSON.parse(content))
      } catch {
        const lines = content
          .split('\n')
          .map((line) => line.trim())
          .filter(Boolean)
        if (lines.length === 0) return false
        try {
          return lines.every((line) => isAgentIdentityValue(JSON.parse(line)))
        } catch {
          return false
        }
      }
    }

    const handleOpenAIImportCodexSession = async (content: string) => {
      const oauthClient = openaiOAuth
      const trimmed = content.trim()
      if (!trimmed) {
        oauthClient.error.value = t('admin.accounts.oauth.openai.codexSessionEmpty')
        return
      }
      if (oauthFlowRef.value?.inputMethod === 'agent_identity' && !isAgentIdentityImportContent(trimmed)) {
        oauthClient.error.value = t('admin.accounts.oauth.openai.agentIdentityInvalid')
        return
      }

      const credentialExtras = buildOpenAICodexImportCredentialExtras()
      if (credentialExtras === null) {
        return
      }

      oauthClient.loading.value = true
      oauthClient.error.value = ''

      try {
        const extra = buildOpenAICodexImportExtra()
        const result = await adminAPI.accounts.importCodexSession({
          content: trimmed,
          name: form.name,
          notes: form.notes || null,
          proxy_id: form.proxy_id,
          concurrency: form.concurrency,
          load_factor: form.load_factor ?? undefined,
          priority: form.priority,
          rate_multiplier: form.rate_multiplier,
          group_ids: form.group_ids,
          expires_at: form.expires_at,
          auto_pause_on_expired: autoPauseOnExpired.value,
          credential_extras: Object.keys(credentialExtras).length > 0 ? credentialExtras : undefined,
          extra: withUpstreamRequestIdHeader(extra),
          update_existing: true,
        })

        const successCount = result.created + result.updated
        const params = {
          created: result.created,
          updated: result.updated,
          skipped: result.skipped,
          failed: result.failed,
        }

        if (successCount > 0 && result.failed === 0) {
          appStore.showSuccess(t('admin.accounts.oauth.openai.codexSessionImportSuccess', params))
          emit('created')
          handleClose()
          return
        }

        const errorText = formatCodexImportMessages(result.errors)
        const warningText = formatCodexImportMessages(result.warnings)
        oauthClient.error.value = [errorText, warningText].filter(Boolean).join('\n')

        if (result.failed === 0) {
          appStore.showWarning(t('admin.accounts.oauth.openai.codexSessionImportSuccess', params))
          return
        }

        if (successCount > 0) {
          appStore.showWarning(t('admin.accounts.oauth.openai.codexSessionImportPartial', params))
          emit('created')
          return
        }

        appStore.showError(t('admin.accounts.oauth.openai.codexSessionImportFailed'))
      } catch (error: any) {
        oauthClient.error.value =
          error.response?.data?.detail ||
          error.response?.data?.message ||
          error.message ||
          t('admin.accounts.oauth.openai.codexSessionImportFailed')
        appStore.showError(oauthClient.error.value)
      } finally {
        oauthClient.loading.value = false
      }
    }

    const handleOpenAIImportCodexPAT = async (accessToken: string) => {
      const oauthClient = openaiOAuth
      const trimmed = accessToken.trim()
      if (!trimmed) {
        oauthClient.error.value = t('admin.accounts.oauth.openai.codexPatEmpty')
        return
      }

      const credentialExtras = buildOpenAICodexImportCredentialExtras()
      if (credentialExtras === null) {
        return
      }

      oauthClient.loading.value = true
      oauthClient.error.value = ''

      try {
        const extra = buildOpenAICodexImportExtra()
        await adminAPI.accounts.createOpenAICodexPAT({
          access_token: trimmed,
          name: form.name,
          notes: form.notes || null,
          proxy_id: form.proxy_id,
          concurrency: form.concurrency,
          load_factor: form.load_factor ?? undefined,
          priority: form.priority,
          rate_multiplier: form.rate_multiplier,
          group_ids: form.group_ids,
          expires_at: form.expires_at,
          auto_pause_on_expired: autoPauseOnExpired.value,
          credential_extras: Object.keys(credentialExtras).length > 0 ? credentialExtras : undefined,
          extra: withUpstreamRequestIdHeader(extra),
        })

        appStore.showSuccess(t('admin.accounts.accountCreated'))
        emit('created')
        handleClose()
      } catch (error: any) {
        oauthClient.error.value =
          error.response?.data?.detail ||
          error.response?.data?.message ||
          error.message ||
          t('admin.accounts.oauth.openai.codexPatImportFailed')
        appStore.showError(oauthClient.error.value)
      } finally {
        oauthClient.loading.value = false
      }
    }

    // OpenAI RT 批量验证和创建（共享逻辑）
    const handleOpenAIBatchRT = async (refreshTokenInput: string, clientId?: string) => {
      const oauthClient = openaiOAuth
      if (!refreshTokenInput.trim()) return

      const refreshTokens = refreshTokenInput
        .split('\n')
        .map((rt) => rt.trim())
        .filter((rt) => rt)

      if (refreshTokens.length === 0) {
        oauthClient.error.value = t('admin.accounts.oauth.openai.pleaseEnterRefreshToken')
        return
      }

      oauthClient.loading.value = true
      oauthClient.error.value = ''

      let successCount = 0
      let failedCount = 0
      const errors: string[] = []
      const shouldCreateOpenAI = form.platform === 'openai'

      try {
        for (let i = 0; i < refreshTokens.length; i++) {
          try {
            const tokenInfo = await oauthClient.validateRefreshToken(
              refreshTokens[i],
              form.proxy_id,
              clientId,
            )
            if (!tokenInfo) {
              failedCount++
              errors.push(`#${i + 1}: ${oauthClient.error.value || 'Validation failed'}`)
              oauthClient.error.value = ''
              continue
            }

            const credentials = oauthClient.buildCredentials(tokenInfo)
            if (clientId) {
              credentials.client_id = clientId
            }
            const oauthExtra = oauthClient.buildExtraInfo(tokenInfo) as Record<string, unknown> | undefined
            const extra = buildOpenAIExtra(oauthExtra)

            // Add model mapping for OpenAI OAuth accounts（透传模式下不应用）
            if (shouldCreateOpenAI && !isOpenAIModelRestrictionDisabled.value) {
              const modelMapping = buildCurrentModelRestrictionMapping()
              if (modelMapping) {
                credentials.model_mapping = modelMapping
              }
            }
            if (shouldCreateOpenAI) {
              const compactModelMapping = buildOpenAICompactModelMapping()
              if (compactModelMapping) {
                credentials.compact_model_mapping = compactModelMapping
              }
            }

            // Generate account name; fallback to email if name is empty (ent schema requires NotEmpty)
            const baseName = form.name || tokenInfo.email || 'OpenAI OAuth Account'
            const accountName = refreshTokens.length > 1 ? `${baseName} #${i + 1}` : baseName

            if (shouldCreateOpenAI) {
              applyCurrentModelReasoningEfforts(credentials)
              await createAccountWithLogin({
                name: accountName,
                notes: form.notes,
                platform: 'openai',
                type: 'oauth',
                credentials,
                extra: withUpstreamRequestIdHeader(extra),
                proxy_id: form.proxy_id,
                concurrency: form.concurrency,
                load_factor: form.load_factor ?? undefined,
                priority: form.priority,
                rate_multiplier: form.rate_multiplier,
                group_ids: form.group_ids,
                expires_at: form.expires_at,
                auto_pause_on_expired: autoPauseOnExpired.value,
              })
            }

            successCount++
          } catch (error: any) {
            failedCount++
            const errMsg = error.response?.data?.detail || error.message || 'Unknown error'
            errors.push(`#${i + 1}: ${errMsg}`)
          }
        }

        // Show results
        if (successCount > 0 && failedCount === 0) {
          appStore.showSuccess(
            refreshTokens.length > 1
              ? t('admin.accounts.oauth.batchSuccess', { count: successCount })
              : t('admin.accounts.accountCreated'),
          )
          emit('created')
          handleClose()
        } else if (successCount > 0 && failedCount > 0) {
          appStore.showWarning(
            t('admin.accounts.oauth.batchPartialSuccess', { success: successCount, failed: failedCount }),
          )
          oauthClient.error.value = errors.join('\n')
          emit('created')
        } else {
          oauthClient.error.value = errors.join('\n')
          appStore.showError(t('admin.accounts.oauth.batchFailed'))
        }
      } finally {
        oauthClient.loading.value = false
      }
    }

    // 手动输入 RT（Codex CLI client_id，默认）
    const handleOpenAIValidateRT = (rt: string) => handleOpenAIBatchRT(rt)

    // 手动输入 Mobile RT
    const handleOpenAIValidateMobileRT = (rt: string) => handleOpenAIBatchRT(rt, OPENAI_MOBILE_RT_CLIENT_ID)

    const handleExchangeCode = () => handleOpenAIExchange(oauthFlowRef.value?.authCode || '')

    const $ = ui.bindings({
      t,
      handleClose,
      submitting,
      isOAuthFlow,
      step,
      goBackToBasicInfo,
      currentOAuthLoading,
      canExchangeCode,
      handleExchangeCode,
      isManualInputMethod,
      oauthStepTitle,
      handleSubmit,
      form,
      loginCredentials,
      ACCOUNT_PLATFORMS,
      accountCategory,
      apiKeyBaseUrlPlaceholder,
      apiKeyBaseUrl,
      baseUrlHint,
      apiKeyValuePlaceholder,
      apiKeyValue,
      apiKeyHint,
      isOpenAIModelRestrictionDisabled,
      modelRestrictionMode,
      syncPreviewCredentials,
      upstreamModelsPreviewed,
      allowedModels,
      modelMappings,
      getModelMappingKey,
      removeModelMapping,
      addModelMapping,
      presetMappings,
      addPresetMapping,
      editQuotaLimit,
      editQuotaDailyLimit,
      editQuotaWeeklyLimit,
      quotaNotifyGlobalEnabled,
      quotaNotifyState,
      editDailyResetMode,
      editDailyResetHour,
      editWeeklyResetMode,
      editWeeklyResetDay,
      editWeeklyResetHour,
      editResetTimezone,
      tempUnschedEnabled,
      tempUnschedPresets,
      addTempUnschedRule,
      tempUnschedRules,
      getTempUnschedRuleKey,
      moveTempUnschedRule,
      removeTempUnschedRule,
      upstreamRequestIdHeader,
      expiresAtInput,
      browserTimeZone,
      openAIImageSizeTiers,
      openaiPassthroughEnabled,
      openaiFlattenNamespacesEnabled,
      openAIWSModeConcurrencyHintKey,
      openAIWSModeOptions,
      openaiResponsesWebSocketV2Mode,
      resetOptions,
      openAILongContextBillingEnabled,
      toggleOpenAILongContextBilling,
      codexCLIOnlyEnabled,
      codexCLIOnlyAppServerEnabled,
      codexFingerprintModeOptions,
      codexFingerprintMode,
      openAICompactModeOptions,
      openAICompactMode,
      openAICompactModelMappings,
      getOpenAICompactModelMappingKey,
      removeOpenAICompactModelMapping,
      addOpenAICompactModelMapping,
      autoPauseOnExpired,
      authStore,
      currentAuthUrl,
      currentSessionId,
      currentOAuthError,
      handleGenerateUrl,
      handleOpenAIValidateRT,
      handleOpenAIValidateMobileRT,
      handleOpenAIImportCodexSession,
      handleOpenAIImportCodexPAT,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: ctx.props.onConfigured ? $.t('admin.accounts.monitor.configure') : $.t('admin.accounts.createAccount'),
          width: 'wide',
          onClose: $.handleClose,
          slots: {
            footer: () =>
              $.step === 1 ? (
                <div className="components-account-create-account-modal__panel-72">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: $.handleClose,
                        type: 'button',
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.dom({
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'create-account-form',
                        disabled: $.submitting,
                        className: '',
                        'data-tour': 'account-form-submit',
                      })}
                    >
                      {$.submitting ? (
                        <LoadingSpinner {...ui.props({ size: 'sm', color: 'inherit', decorative: true })} />
                      ) : null}{' '}
                      {ui.text(
                          ctx.props.onConfigured
                            ? $.t('admin.accounts.monitor.save')
                            : $.isOAuthFlow
                          ? $.t('common.next')
                          : $.submitting
                            ? $.t('admin.accounts.creating')
                            : $.t('common.create'),
                      )}
                    </LiquidButton>
                  }
                </div>
              ) : (
                <div className="components-account-create-account-modal__panel-73">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: '',
                        onClick: $.goBackToBasicInfo,
                      })}
                    >
                      {ui.text($.t('common.back'))}
                    </LiquidButton>
                  }
                  {$.isManualInputMethod ? (
                    <LiquidButton
                      {...ui.props({
                        'aria-busy': $.currentOAuthLoading,
                        type: 'button',
                        disabled: !$.canExchangeCode,
                        className: '',
                        onClick: $.handleExchangeCode,
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            loading: $.currentOAuthLoading,
                            loadingText: $.t('admin.accounts.oauth.verifying'),
                          })}
                        >
                          {ui.text($.t('admin.accounts.oauth.completeAuth'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  ) : null}
                </div>
              ),
          },
        })}
      >
        {$.isOAuthFlow && !ctx.props.onConfigured ? (
          <div className="components-account-create-account-modal__panel">
            {
              <div className="components-account-create-account-modal__panel-2">
                {
                  <div className="components-account-create-account-modal__panel-3">
                    {
                      <div
                        {...ui.dom({
                          className: [
                            'components-account-create-account-modal__panel-80',
                            $.step >= 1
                              ? 'components-account-create-account-modal__panel-81'
                              : 'components-account-create-account-modal__panel-82',
                          ],
                        })}
                      >
                        {' 1 '}
                      </div>
                    }
                    {
                      <span className="components-account-create-account-modal__text">
                        {ui.text($.t('admin.accounts.oauth.authMethod'))}
                      </span>
                    }
                  </div>
                }
                {<div className="components-account-create-account-modal__panel-4" />}
                {
                  <div className="components-account-create-account-modal__panel-3">
                    {
                      <div
                        {...ui.dom({
                          className: [
                            'components-account-create-account-modal__panel-80',
                            $.step >= 2
                              ? 'components-account-create-account-modal__panel-81'
                              : 'components-account-create-account-modal__panel-82',
                          ],
                        })}
                      >
                        {' 2 '}
                      </div>
                    }
                    {
                      <span className="components-account-create-account-modal__text">
                        {ui.text($.oauthStepTitle)}
                      </span>
                    }
                  </div>
                }
              </div>
            }
          </div>
        ) : null}
        {$.step === 1 ? (
          <form
            {...ui.dom({
              id: 'create-account-form',
              onSubmit: ui.event(['prevent'], $.handleSubmit),
              className: 'components-account-create-account-modal__form',
            })}
          >
            {
              <div>
                <label className="input-label">
                  {ctx.props.onConfigured ? $.t('admin.accounts.monitor.prefix') : $.t('admin.accounts.accountName')}
                </label>
                {
                  <LiquidInput
                    {...ui.dom(
                      {
                        type: 'text',
                      required: !ctx.props.onConfigured,
                        className: 'input',
                      placeholder: ctx.props.onConfigured ? $.t('admin.accounts.monitor.prefixHint') : $.t('admin.accounts.enterAccountName'),
                        'data-tour': 'account-form-name',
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
              {!ctx.props.onConfigured && $.isOAuthFlow && (
              <AccountLoginFields
                {...ui.props({
                  active: ctx.props.show,
                  modelValue: $.loginCredentials,
                  onUpdateModelValue: ($next: any) => {
                    $.loginCredentials = $next
                  },
                })}
              />
              )}
            {
              <div>
                {<label className="input-label">{ui.text($.t('admin.accounts.notes'))}</label>}
                {
                  <LiquidTextarea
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
            {
              <div>
                {<label className="input-label">{ui.text($.t('admin.accounts.platform'))}</label>}
                {
                  <div
                    className="components-account-create-account-modal__panel-5"
                    data-tour="account-form-platform"
                  >
                    {ui.list($.ACCOUNT_PLATFORMS, (platform) => (
                      <LiquidButton
                        key={platform}
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          'aria-pressed': $.form.platform === platform,
                          className: [
                            'components-account-create-account-modal__action-14',
                            $.form.platform === platform
                              ? 'components-account-create-account-modal__action-17'
                              : 'components-account-create-account-modal__action-16',
                          ],
                          onClick: () => {
                            $.form.platform = platform
                          },
                        })}
                      >
                        {<PlatformIcon {...ui.props({ platform: platform, size: 'sm' })} />}{' '}
                        {ui.text($.t(`admin.accounts.platforms.${platform}`))}
                      </LiquidButton>
                    ))}
                  </div>
                }
              </div>
            }
            {$.form.platform === 'openai' ? (
              <div>
                {<label className="input-label">{ui.text($.t('admin.accounts.accountType'))}</label>}
                {
                  <div
                    className="components-account-create-account-modal__panel-8"
                    data-tour="account-form-type"
                  >
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.accountCategory = 'oauth-based'
                          },
                          className: [
                            'components-account-create-account-modal__action-24',
                            $.accountCategory === 'oauth-based'
                              ? 'components-account-create-account-modal__action-33'
                              : 'components-account-create-account-modal__action-34',
                          ],
                        })}
                      >
                        {
                          <div
                            {...ui.dom({
                              className: [
                                'components-account-create-account-modal__panel-83',
                                $.accountCategory === 'oauth-based'
                                  ? 'components-account-create-account-modal__panel-89'
                                  : 'components-account-create-account-modal__panel-85',
                              ],
                            })}
                          >
                            {<Icon {...ui.props({ name: 'key', size: 'sm' })} />}
                          </div>
                        }
                        {
                          <div>
                            {
                              <span className="components-account-create-account-modal__text-2">
                                {'OAuth'}
                              </span>
                            }
                            {
                              <span className="components-account-create-account-modal__text-3">
                                {ui.text($.t('admin.accounts.types.chatgptOauth'))}
                              </span>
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
                            $.accountCategory = 'apikey'
                          },
                          className: [
                            'components-account-create-account-modal__action-24',
                            $.accountCategory === 'apikey'
                              ? 'components-account-create-account-modal__action-27'
                              : 'components-account-create-account-modal__action-28',
                          ],
                        })}
                      >
                        {
                          <div
                            {...ui.dom({
                              className: [
                                'components-account-create-account-modal__panel-83',
                                $.accountCategory === 'apikey'
                                  ? 'components-account-create-account-modal__panel-86'
                                  : 'components-account-create-account-modal__panel-85',
                              ],
                            })}
                          >
                            {<Icon {...ui.props({ name: 'key', size: 'sm' })} />}
                          </div>
                        }
                        {
                          <div>
                            {
                              <span className="components-account-create-account-modal__text-2">
                                {'API Key'}
                              </span>
                            }
                            {
                              <span className="components-account-create-account-modal__text-3">
                                {ui.text($.t('admin.accounts.types.responsesApi'))}
                              </span>
                            }
                          </div>
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.form.type === 'apikey' ? (
              <div className="components-account-create-account-modal__panel-23">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.baseUrl'))}</label>}
                    {
                      <LiquidInput
                        {...ui.dom(
                          { type: 'text', className: 'input', placeholder: $.apiKeyBaseUrlPlaceholder },
                          ui.control(
                            'input',
                            'text',
                            $.apiKeyBaseUrl,
                            ($next: any) => {
                              $.apiKeyBaseUrl = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {$.baseUrlHint ? <p className="input-hint">{ui.text($.baseUrlHint)}</p> : null}
                  </div>
                }
                      {!ctx.props.onConfigured && (
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.apiKeyRequired'))}</label>}
                    {
                      <LiquidInput
                        {...ui.dom(
                          {
                            type: 'password',
                            required: true,
                            className: 'components-account-create-account-modal__field input',
                            placeholder: $.apiKeyValuePlaceholder,
                          },
                          ui.control(
                            'input',
                            'password',
                            $.apiKeyValue,
                            ($next: any) => {
                              $.apiKeyValue = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {$.apiKeyHint ? <p className="input-hint">{ui.text($.apiKeyHint)}</p> : null}
                  </div>
                      )}
                {
                  <div className="components-account-create-account-modal__panel-30">
                    {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                    {
                      <div className="components-account-create-account-modal__panel-38">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'whitelist'
                              },
                              className: [
                                'components-account-create-account-modal__action-43',
                                $.modelRestrictionMode === 'whitelist'
                                  ? 'components-account-create-account-modal__action-44'
                                  : 'components-account-create-account-modal__action-45',
                              ],
                            })}
                          >
                            {
                              <svg
                                className="components-account-create-account-modal__icon-4"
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
                                'components-account-create-account-modal__action-43',
                                $.modelRestrictionMode === 'mapping'
                                  ? 'components-account-create-account-modal__action-46'
                                  : 'components-account-create-account-modal__action-45',
                              ],
                            })}
                          >
                            {
                              <svg
                                className="components-account-create-account-modal__icon-4"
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
                              platform: $.form.platform,
                              accountType: 'apikey',
                              syncCredentials: $.syncPreviewCredentials,
                              onUpstreamSynced: () => {
                                $.upstreamModelsPreviewed = true
                              },
                              modelValue: $.allowedModels,
                              onUpdateModelValue: ($next: any) => {
                                $.allowedModels = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-create-account-modal__text-3">
                            {ui.text(
                              $.t('admin.accounts.selectedModels', {
                                count: $.allowedModels.length,
                              }),
                            )}{' '}
                            {$.allowedModels.length === 0 ? (
                              <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                            ) : null}
                          </p>
                        }
                      </div>
                    ) : (
                      <div>
                        {
                          <div className="components-account-create-account-modal__panel-31">
                            {
                              <p className="components-account-create-account-modal__description">
                                {
                                  <svg
                                    className="components-account-create-account-modal__icon-3"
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
                          <div className="components-account-create-account-modal__panel-32">
                            {ui.list($.modelMappings, (mapping, index) => (
                              <div
                                key={$.getModelMappingKey(mapping)}
                                className="components-account-create-account-modal__panel-34"
                              >
                                {
                                  <LiquidInput
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className:
                                          'components-account-create-account-modal__field-4 input',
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
                                    className="components-account-create-account-modal__icon-2"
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
                                  <LiquidInput
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className:
                                          'components-account-create-account-modal__field-4 input',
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
                                      className: 'components-account-create-account-modal__action-4',
                                    })}
                                  >
                                    {
                                      <svg
                                        className="components-account-create-account-modal__icon"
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
                              className: 'components-account-create-account-modal__action-5',
                            })}
                          >
                            {
                              <svg
                                className="components-account-create-account-modal__icon-3"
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
                          <div className="components-account-create-account-modal__panel-35">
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
                                    'components-account-create-account-modal__action-42',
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
            {$.form.type === 'apikey' ? (
              <div className="components-account-create-account-modal__panel-44">
                {
                  <div className="components-account-create-account-modal__panel-45">
                    {
                      <h3 className="components-account-create-account-modal__heading input-label">
                        {ui.text($.t('admin.accounts.quotaControl.title'))}
                      </h3>
                    }
                    {
                      <p className="components-account-create-account-modal__panel-18">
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
                      dailyResetMode: $.editDailyResetMode,
                      dailyResetHour: $.editDailyResetHour,
                      weeklyResetMode: $.editWeeklyResetMode,
                      weeklyResetDay: $.editWeeklyResetDay,
                      weeklyResetHour: $.editWeeklyResetHour,
                      resetTimezone: $.editResetTimezone,
                      onUpdateTotalLimit: ($event: any) => {
                        $.editQuotaLimit = $event
                      },
                      onUpdateDailyLimit: ($event: any) => {
                        $.editQuotaDailyLimit = $event
                      },
                      onUpdateWeeklyLimit: ($event: any) => {
                        $.editQuotaWeeklyLimit = $event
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
                    })}
                  />
                }
              </div>
            ) : null}
            {$.isOAuthFlow ? (
              <div className="components-account-create-account-modal__panel-30">
                {<label className="input-label">{ui.text($.t('admin.accounts.modelRestriction'))}</label>}
                {$.isOpenAIModelRestrictionDisabled ? (
                  <div className="components-account-create-account-modal__panel-37">
                    {
                      <p className="components-account-create-account-modal__description-3">
                        {ui.text($.t('admin.accounts.openai.modelRestrictionDisabledByPassthrough'))}
                      </p>
                    }
                  </div>
                ) : (
                  <>
                    {
                      <div className="components-account-create-account-modal__panel-38">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.modelRestrictionMode = 'whitelist'
                              },
                              className: [
                                'components-account-create-account-modal__action-43',
                                $.modelRestrictionMode === 'whitelist'
                                  ? 'components-account-create-account-modal__action-44'
                                  : 'components-account-create-account-modal__action-45',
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
                                'components-account-create-account-modal__action-43',
                                $.modelRestrictionMode === 'mapping'
                                  ? 'components-account-create-account-modal__action-46'
                                  : 'components-account-create-account-modal__action-45',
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
                              platform: $.form.platform,
                              syncCredentials: $.syncPreviewCredentials,
                              onUpstreamSynced: () => {
                                $.upstreamModelsPreviewed = true
                              },
                              modelValue: $.allowedModels,
                              onUpdateModelValue: ($next: any) => {
                                $.allowedModels = $next
                              },
                            })}
                          />
                        }
                        {
                          <p className="components-account-create-account-modal__text-3">
                            {ui.text(
                              $.t('admin.accounts.selectedModels', {
                                count: $.allowedModels.length,
                              }),
                            )}{' '}
                            {$.allowedModels.length === 0 ? (
                              <span>{ui.text($.t('admin.accounts.supportsAllModels'))}</span>
                            ) : null}
                          </p>
                        }
                      </div>
                    ) : (
                      <div>
                        {
                          <div className="components-account-create-account-modal__panel-31">
                            {
                              <p className="components-account-create-account-modal__description">
                                {ui.text($.t('admin.accounts.mapRequestModels'))}
                              </p>
                            }
                          </div>
                        }
                        {$.modelMappings.length > 0 ? (
                          <div className="components-account-create-account-modal__panel-32">
                            {ui.list($.modelMappings, (mapping, index) => (
                              <div
                                key={'oauth-' + $.getModelMappingKey(mapping)}
                                className="components-account-create-account-modal__panel-34"
                              >
                                {
                                  <LiquidInput
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-create-account-modal__field-4 input',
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
                                    className="components-account-create-account-modal__icon-2"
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
                                  <LiquidInput
                                    {...ui.dom(
                                      {
                                        type: 'text',
                                        className: 'components-account-create-account-modal__field-4 input',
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
                                      className: 'components-account-create-account-modal__action-4',
                                    })}
                                  >
                                    {
                                      <svg
                                        className="components-account-create-account-modal__icon"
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
                              className: 'components-account-create-account-modal__action-5',
                            })}
                          >
                            {' + '}
                            {ui.text($.t('admin.accounts.addMapping'))}
                          </LiquidButton>
                        }
                        {
                          <div className="components-account-create-account-modal__panel-35">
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
                                    'components-account-create-account-modal__action-42',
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
            {!ctx.props.onConfigured && $.accountCategory === 'oauth-based' && (
              <div className="components-account-create-account-modal__panel-44">
                {
                  <div className="components-account-create-account-modal__panel-39">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.tempUnschedulable.title'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.tempUnschedulable.hint'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        checked={Boolean($.tempUnschedEnabled)}
                        onCheckedChange={(checked) => { $.tempUnschedEnabled = checked }}
                      />
                    }
                  </div>
                }
                {$.tempUnschedEnabled ? (
                  <div className="components-account-create-account-modal__panel-41">
                    {
                      <div className="components-account-create-account-modal__panel-40">
                        {
                          <p className="components-account-create-account-modal__description-4">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationTriangle',
                                  size: 'sm',
                                  className: 'components-account-create-account-modal__icon-5',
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
                      <div className="components-account-create-account-modal__panel-35">
                        {ui.list($.tempUnschedPresets, (preset) => (
                          <LiquidButton
                            key={preset.label}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.addTempUnschedRule(preset.rule)
                              },
                              className: 'components-account-create-account-modal__action-10',
                            })}
                          >
                            {' + '}
                            {ui.text(preset.label)}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {$.tempUnschedRules.length > 0 ? (
                      <div className="components-account-create-account-modal__panel-41">
                        {ui.list($.tempUnschedRules, (rule, index) => (
                          <div
                            key={$.getTempUnschedRuleKey(rule)}
                            className="components-account-create-account-modal__panel-47"
                          >
                            {
                              <div className="components-account-create-account-modal__panel-48">
                                {
                                  <span className="components-account-create-account-modal__text-13">
                                    {ui.text(
                                      $.t('admin.accounts.tempUnschedulable.ruleIndex', {
                                        index: index + 1,
                                      }),
                                    )}
                                  </span>
                                }
                                {
                                  <div className="components-account-create-account-modal__panel-34">
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          disabled: index === 0,
                                          onClick: () => {
                                            $.moveTempUnschedRule(index, -1)
                                          },
                                          className: 'components-account-create-account-modal__action-11',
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
                                          className: 'components-account-create-account-modal__action-11',
                                        })}
                                      >
                                        {
                                          <svg
                                            className="components-account-create-account-modal__icon"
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
                                          className: 'components-account-create-account-modal__action-12',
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
                              <div className="components-account-create-account-modal__panel-49">
                                {
                                  <div>
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.errorCode'))}
                                      </label>
                                    }
                                    {
                                      <LiquidInput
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
                                      <LiquidInput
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
                                  <div className="components-account-create-account-modal__panel-50">
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.keywords'))}
                                      </label>
                                    }
                                    {
                                      <LiquidInput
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
                                  <div className="components-account-create-account-modal__panel-50">
                                    {
                                      <label className="input-label">
                                        {ui.text($.t('admin.accounts.tempUnschedulable.description'))}
                                      </label>
                                    }
                                    {
                                      <LiquidInput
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
                          className: 'components-account-create-account-modal__action-13',
                        })}
                      >
                        {
                          <svg
                            className="components-account-create-account-modal__icon-3"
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
            )}
            {
              <div>
                {
                  <div className="components-account-create-account-modal__panel-58">
                    {
                      <label className="components-account-create-account-modal__label input-label">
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
            }
            {!ctx.props.onConfigured && (
              <UpstreamRequestIdHeaderField
                {...ui.props({
                  platform: $.form.platform,
                  type: $.form.type,
                  modelValue: $.upstreamRequestIdHeader,
                  onUpdateModelValue: ($next: any) => {
                    $.upstreamRequestIdHeader = $next
                  },
                })}
              />
            )}
            {
              <div className="components-account-create-account-modal__panel-59">
                {
                  <div>
                    {<label className="input-label">{ui.text($.t('admin.accounts.concurrency'))}</label>}
                    {
                      <LiquidInput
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
                      <LiquidInput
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
                      <LiquidInput
                        {...ui.dom(
                          {
                            type: 'number',
                            min: '1',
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
                      <LiquidInput
                        {...ui.dom(
                          { type: 'number', min: '0', step: '0.001', className: 'input' },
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
                    {<p className="input-hint">{ui.text($.t('admin.accounts.billingRateMultiplierHint'))}</p>}
                  </div>
                }
              </div>
            }
            {
              <div className="components-account-create-account-modal__panel-30">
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
                    {ui.text($.t($.form.type === 'oauth' ? 'admin.accounts.initialExpiryHint' : 'admin.accounts.expiresAtHint'))}{' '}
                    {ui.text(
                      $.t('admin.accounts.expiresAtTimezoneHint', {
                        timezone: $.browserTimeZone,
                      }),
                    )}
                  </p>
                }
              </div>
            }
            {!ctx.props.onConfigured && $.accountCategory === 'oauth-based' && $.form.platform === 'openai' ? (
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
            {!ctx.props.onConfigured && $.accountCategory === 'oauth-based' && $.form.platform === 'openai' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.oauthPassthrough'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.oauthPassthroughDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        checked={Boolean($.openaiPassthroughEnabled)}
                        onCheckedChange={(checked) => { $.openaiPassthroughEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.form.platform === 'openai' && $.form.type === 'oauth' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.flattenNamespaces'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.flattenNamespacesDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        data-testid={'create-openai-flatten-namespaces-toggle'}
                        checked={Boolean($.openaiFlattenNamespacesEnabled)}
                        onCheckedChange={(checked) => { $.openaiFlattenNamespacesEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {!ctx.props.onConfigured && $.form.platform === 'openai' &&
            $.accountCategory === 'oauth-based' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.wsMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.wsModeDesc'))}
                          </p>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t($.openAIWSModeConcurrencyHintKey))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-create-account-modal__panel-60">
                        {
                          <Select
                            {...ui.props({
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
            {$.form.platform === 'openai' &&
            $.form.type === 'oauth' &&
            $.accountCategory === 'oauth-based' ? (
              <OpenAIResetCreditFields
                {...ui.props({
                  modelValue: $.resetOptions,
                  onUpdateModelValue: ($next: any) => {
                    $.resetOptions = $next
                  },
                })}
              />
            ) : null}
            {!ctx.props.onConfigured && $.form.platform === 'openai' &&
            $.accountCategory === 'oauth-based' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-61">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.longContextBilling'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.longContextBillingDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        data-testid="openai-long-context-billing-toggle"
                        aria-label={$.t('admin.accounts.openai.longContextBilling')}
                        checked={$.openAILongContextBillingEnabled}
                        onCheckedChange={$.toggleOpenAILongContextBilling}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {!ctx.props.onConfigured && $.form.platform === 'openai' && $.accountCategory === 'oauth-based' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnly'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        checked={Boolean($.codexCLIOnlyEnabled)}
                        onCheckedChange={(checked) => { $.codexCLIOnlyEnabled = checked }}
                      />
                    }
                  </div>
                }
                {$.codexCLIOnlyEnabled ? (
                  <div className="components-account-create-account-modal__panel-62">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServer'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServerDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        checked={Boolean($.codexCLIOnlyAppServerEnabled)}
                        onCheckedChange={(checked) => { $.codexCLIOnlyAppServerEnabled = checked }}
                      />
                    }
                  </div>
                ) : null}
              </div>
            ) : null}
            {!ctx.props.onConfigured && $.form.platform === 'openai' && $.accountCategory === 'oauth-based' ? (
              <div className="components-account-create-account-modal__panel-30">
                {
                  <div className="components-account-create-account-modal__panel-61">
                    {
                      <div className="components-account-create-account-modal__panel-16">
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.codexFingerprintMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.codexFingerprintModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-create-account-modal__panel-63">
                        {
                          <Select
                            {...ui.props({
                              'data-testid': 'create-codex-fingerprint-mode-select',
                              options: $.codexFingerprintModeOptions,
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
            {!ctx.props.onConfigured && $.form.platform === 'openai' &&
            $.accountCategory === 'oauth-based' ? (
              <div className="components-account-create-account-modal__panel-44">
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.openai.compactMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.openai.compactModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-account-create-account-modal__panel-64">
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
                      <div className="components-account-create-account-modal__panel-32">
                        {ui.list($.openAICompactModelMappings, (mapping, index) => (
                          <div
                            key={$.getOpenAICompactModelMappingKey(mapping)}
                            className="components-account-create-account-modal__panel-34"
                          >
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-create-account-modal__field-4 input',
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
                            {<span className="components-account-create-account-modal__text-12">{'→'}</span>}
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-create-account-modal__field-4 input',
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
                                  className: 'components-account-create-account-modal__action-8',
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
                          className: 'components-account-create-account-modal__action-9',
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
            {!ctx.props.onConfigured && $.accountCategory === 'oauth-based' && (
              <div>
                {
                  <div className="components-account-create-account-modal__panel-12">
                    {
                      <div>
                        {
                          <label className="components-account-create-account-modal__label input-label">
                            {ui.text($.t('admin.accounts.autoPauseOnExpired'))}
                          </label>
                        }
                        {
                          <p className="components-account-create-account-modal__panel-18">
                            {ui.text($.t('admin.accounts.autoPauseOnExpiredDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidSwitch
                        checked={Boolean($.autoPauseOnExpired)}
                        onCheckedChange={(checked) => { $.autoPauseOnExpired = checked }}
                      />
                    }
                  </div>
                }
              </div>
            )}
            {
              <div className="components-account-create-account-modal__panel-30">
                {!$.authStore.isSimpleMode ? (
                  <GroupSelector
                    {...ui.props({
                      groups: ctx.props.groups,
                      platform: $.form.platform,
                      'data-tour': 'account-form-groups',
                      modelValue: $.form.group_ids,
                      onUpdateModelValue: ($next: any) => {
                        $.form.group_ids = $next
                      },
                    })}
                  />
                ) : null}
              </div>
            }
          </form>
        ) : (
          <div className="components-account-create-account-modal__form">
            {
              <OAuthAuthorizationFlow
                {...ui.props({
                  ref: ctx.attach('oauthFlowRef', oauthFlowRef),
                  addMethod: 'oauth',
                  authUrl: $.currentAuthUrl,
                  sessionId: $.currentSessionId,
                  loading: $.currentOAuthLoading,
                  error: $.currentOAuthError,
                  showHelp: false,
                  showProxyWarning: false,
                  allowMultiple: false,
                  showCookieOption: false,
                  showRefreshTokenOption: true,
                  showMobileRefreshTokenOption: true,
                  showCodexSessionImportOption: true,
                  showAgentIdentityOption: true,
                  showManualOption: true,
                  initialInputMethod: 'manual',
                  showCodexPatOption: true,
                  platform: 'openai',
                  onGenerateUrl: $.handleGenerateUrl,
                  onValidateRefreshToken: $.handleOpenAIValidateRT,
                  onValidateMobileRefreshToken: $.handleOpenAIValidateMobileRT,
                  onImportCodexSession: $.handleOpenAIImportCodexSession,
                  onImportCodexPat: $.handleOpenAIImportCodexPAT,
                })}
              />
            }
          </div>
        )}
      </BaseDialog>
    )
  },
)
