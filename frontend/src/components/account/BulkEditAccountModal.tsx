import { LiquidButton, LiquidSwitch, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type {
  Proxy as ProxyConfig,
  AdminGroup,
  AccountPlatform,
  AccountType,
  OpenAICompactMode,
} from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import ProxySelector from '@/components/common/ProxySelector'
import GroupSelector from '@/components/common/GroupSelector'
import ModelWhitelistSelector from '@/components/account/ModelWhitelistSelector'
import Icon from '@/components/icons/Icon'
import {
  buildModelMappingObject as buildModelMappingPayload,
  buildModelReasoningEffortsObject,
  getPresetMappingsByPlatform,
} from '@/composables/useModelWhitelist'
import GrokBaseUrlPresets from '@/components/account/GrokBaseUrlPresets'
import OpenAIResetCreditFields from './OpenAIResetCreditFields'
import { resetCreditExtra, resetCreditOptions } from './openaiResetCredit'
import Toggle from '@/components/common/Toggle'
import OpenAIImageSizeTiersField from '@/components/account/OpenAIImageSizeTiersField'
import {
  OPENAI_IMAGE_SIZE_TIERS,
  OPENAI_IMAGE_SIZE_TIERS_EXTRA_KEY,
  openAIImageSizeTiersPayload,
  type OpenAIImageSizeTier,
} from '@/components/account/openaiImageSizeTiers'
import {
  OPENAI_WS_MODE_CTX_POOL,
  OPENAI_WS_MODE_OFF,
  OPENAI_WS_MODE_PASSTHROUGH,
  OPENAI_WS_MODE_HTTP_BRIDGE,
  isOpenAIWSModeEnabled,
  resolveOpenAIWSModeConcurrencyHintKey,
} from '@/utils/openaiWsMode'
import type { OpenAIWSMode } from '@/utils/openaiWsMode'

import * as ui from '@/ui/view'

export default ui.view(
  'BulkEditAccountModal',
  [
    'show',
    'accountIds',
    'upstreamAccountId',
    'upstreamAccountType',
    'upstreamAccountPlatform',
    'selectedPlatforms',
    'selectedTypes',
    'selectedTiers',
    'target',
    'proxies',
    'groups',
  ],
  ['onClose', 'onUpdated'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      accountIds: string[]
      upstreamAccountId?: string
      upstreamAccountType?: AccountType
      upstreamAccountPlatform?: AccountPlatform
      selectedPlatforms: AccountPlatform[]
      selectedTypes: AccountType[]
      selectedTiers: string[]
      target?: {
        mode: 'selected' | 'filtered'
        filters?: Record<string, unknown>
        previewCount?: number
        selectedPlatforms?: AccountPlatform[]
        selectedTypes?: AccountType[]
        selectedTiers?: string[]
      }
      proxies: ProxyConfig[]
      groups: AdminGroup[]
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<{
      close: []
      updated: []
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    // Platform awareness
    const targetMode = computed(() => props.target?.mode ?? 'selected')
    const targetPreviewCount = computed(() => props.target?.previewCount ?? props.accountIds.length)
    const targetSelectedPlatforms = computed(() => props.target?.selectedPlatforms ?? props.selectedPlatforms)
    const targetSelectedTypes = computed(() => props.target?.selectedTypes ?? props.selectedTypes)
    const includesApiKey = computed(() => targetSelectedTypes.value.includes('apikey'))
    const modelRestrictionPlatform = computed<AccountPlatform | null>(() =>
      targetSelectedPlatforms.value.length === 1 ? targetSelectedPlatforms.value[0] : null,
    )
    // Grok 快捷端点仅在所选账号全部为 grok 平台时展示（其他平台不显示）
    const allTargetsGrok = computed(
      () =>
        targetSelectedPlatforms.value.length > 0 && targetSelectedPlatforms.value.every((p) => p === 'grok'),
    )
    const isMixedPlatform = computed(() => targetSelectedPlatforms.value.length > 1)

    const allOpenAIOAuth = computed(() => {
      return (
        targetSelectedPlatforms.value.length === 1 &&
        targetSelectedPlatforms.value[0] === 'openai' &&
        targetSelectedTypes.value.length > 0 &&
        targetSelectedTypes.value.every((t) => t === 'oauth' || t === 'setup-token')
      )
    })

    // 严格 OAuth（不含 setup-token）：namespace 摊平兼容开关只对 OAuth 账号生效
    const allOpenAIOAuthOnly = computed(() => {
      return (
        targetSelectedPlatforms.value.length === 1 &&
        targetSelectedPlatforms.value[0] === 'openai' &&
        targetSelectedTypes.value.length > 0 &&
        targetSelectedTypes.value.every((t) => t === 'oauth')
      )
    })

    // 是否全部为 Anthropic OAuth/SetupToken（RPM 配置仅在此条件下显示）
    const allAnthropicOAuthOrSetupToken = computed(() => {
      return (
        targetSelectedPlatforms.value.length === 1 &&
        targetSelectedPlatforms.value[0] === 'anthropic' &&
        targetSelectedTypes.value.every((t) => t === 'oauth' || t === 'setup-token')
      )
    })

    const filteredPresets = computed(() => {
      if (targetSelectedPlatforms.value.length === 0) return []

      const dedupedPresets = new Map<string, ReturnType<typeof getPresetMappingsByPlatform>[number]>()
      for (const platform of targetSelectedPlatforms.value) {
        for (const preset of getPresetMappingsByPlatform(platform)) {
          const key = `${preset.from}=>${preset.to}`
          if (!dedupedPresets.has(key)) {
            dedupedPresets.set(key, preset)
          }
        }
      }

      return Array.from(dedupedPresets.values())
    })

    // Model mapping type
    interface ModelMapping {
      from: string
      to: string
      reasoning_effort?: string
    }

    // State - field enable flags
    const enableBaseUrl = ref(false)
    const enableModelRestriction = ref(false)
    const enableCustomErrorCodes = ref(false)
    const enableInterceptWarmup = ref(false)
    const enableProxy = ref(false)
    const enableConcurrency = ref(false)
    const enableLoadFactor = ref(false)
    const enablePriority = ref(false)
    const enableRateMultiplier = ref(false)
    const enableStatus = ref(false)
    const enableGroups = ref(false)
    const enableOpenAIPassthrough = ref(false)
    const enableOpenAIFlattenNamespaces = ref(false)
    const enableOpenAILongContextBilling = ref(false)
    const enableOpenAIImageSizeTiers = ref(false)
    const enableOpenAIWSMode = ref(false)
    const enableCodexCLIOnly = ref(false)
    const enableCodexCLIOnlyAppServer = ref(false)
    const enableOpenAICompactMode = ref(false)
    const enableOpenAICompactModelMapping = ref(false)
    const enableRpmLimit = ref(false)

    // State - field values
    const submitting = ref(false)
    const baseUrl = ref('')
    const modelRestrictionMode = ref<'whitelist' | 'mapping'>('whitelist')
    const allowedModels = ref<string[]>([])
    const modelMappings = ref<ModelMapping[]>([])
    const reasoningEffortOptions = computed(() =>
      ['minimal', 'low', 'medium', 'high', 'xhigh', 'max', 'ultra'].map((value) => ({ value, label: value })),
    )
    const selectedErrorCodes = ref<number[]>([])
    const customErrorCodeInput = ref<number | null>(null)
    const interceptWarmupRequests = ref(false)
    const proxyId = ref<string | null>(null)
    const concurrency = ref(1)
    const loadFactor = ref<number | null>(null)
    const priority = ref(1)
    const rateMultiplier = ref(1)
    const status = ref<'active' | 'inactive'>('active')
    const groupIds = ref<string[]>([])
    const openaiPassthroughEnabled = ref(false)
    // Codex namespace 工具摊平兼容开关（仅 OAuth），缺省关闭即原样保留
    const openaiFlattenNamespacesEnabled = ref(false)
    const resetOptions = ref(resetCreditOptions())
    const applyResetOptions = ref(false)
    const openAILongContextBillingEnabled = ref(false)
    const openAIImageSizeTiers = ref<OpenAIImageSizeTier[]>([...OPENAI_IMAGE_SIZE_TIERS])
    const openaiOAuthResponsesWebSocketV2Mode = ref<OpenAIWSMode>(OPENAI_WS_MODE_OFF)
    const codexCLIOnlyEnabled = ref(false)
    const codexCLIOnlyAppServerEnabled = ref(false)
    type CodexFingerprintMode = 'off' | 'device' | 'session' | 'full'
    const enableCodexFingerprintMode = ref(false)
    const codexFingerprintMode = ref<CodexFingerprintMode>('off')
    const codexFingerprintModeOptions = computed(() => [
      { value: 'off' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintOff') },
      { value: 'device' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintDevice') },
      { value: 'session' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintSession') },
      { value: 'full' as CodexFingerprintMode, label: t('admin.accounts.openai.codexFingerprintFull') },
    ])
    const openAICompactMode = ref<OpenAICompactMode>('auto')
    const openAICompactModelMappings = ref<ModelMapping[]>([])
    const rpmLimitEnabled = ref(false)
    const bulkBaseRpm = ref<number | null>(null)
    const bulkRpmStrategy = ref<'tiered' | 'sticky_exempt'>('tiered')
    const bulkRpmStickyBuffer = ref<number | null>(null)
    const userMsgQueueMode = ref<string | null>(null)
    const umqModeOptions = computed(() => [
      { value: '', label: t('admin.accounts.quotaControl.rpmLimit.umqModeOff') },
      { value: 'throttle', label: t('admin.accounts.quotaControl.rpmLimit.umqModeThrottle') },
      { value: 'serialize', label: t('admin.accounts.quotaControl.rpmLimit.umqModeSerialize') },
    ])

    // Common HTTP error codes
    const commonErrorCodes = [
      { value: 401, label: 'Unauthorized' },
      { value: 403, label: 'Forbidden' },
      { value: 429, label: 'Rate Limit' },
      { value: 500, label: 'Server Error' },
      { value: 502, label: 'Bad Gateway' },
      { value: 503, label: 'Unavailable' },
      { value: 529, label: 'Overloaded' },
    ]

    const statusOptions = computed(() => [
      { value: 'active', label: t('common.active') },
      { value: 'inactive', label: t('common.inactive') },
    ])
    const isOpenAIModelRestrictionDisabled = computed(
      () =>
        allOpenAIOAuth.value && enableOpenAIPassthrough.value && openaiPassthroughEnabled.value,
    )

    const openAIWSModeOptions = computed(() => [
      { value: OPENAI_WS_MODE_OFF, label: t('admin.accounts.openai.wsModeOff') },
      { value: OPENAI_WS_MODE_CTX_POOL, label: t('admin.accounts.openai.wsModeCtxPool') },
      { value: OPENAI_WS_MODE_PASSTHROUGH, label: t('admin.accounts.openai.wsModePassthrough') },
      { value: OPENAI_WS_MODE_HTTP_BRIDGE, label: t('admin.accounts.openai.wsModeHttpBridge') },
    ])
    const openAICompactModeOptions = computed(() => [
      { value: 'auto', label: t('admin.accounts.openai.compactModeAuto') },
      { value: 'force_on', label: t('admin.accounts.openai.compactModeForceOn') },
      { value: 'force_off', label: t('admin.accounts.openai.compactModeForceOff') },
    ])
    const openAIWSModeConcurrencyHintKey = computed(() =>
      resolveOpenAIWSModeConcurrencyHintKey(openaiOAuthResponsesWebSocketV2Mode.value),
    )

    // Model mapping helpers
    const addModelMapping = () => {
      modelMappings.value.push({ from: '', to: '', reasoning_effort: '' })
    }

    const removeModelMapping = (index: number) => {
      modelMappings.value.splice(index, 1)
    }

    const addOpenAICompactModelMapping = () => {
      openAICompactModelMappings.value.push({ from: '', to: '' })
    }

    const removeOpenAICompactModelMapping = (index: number) => {
      openAICompactModelMappings.value.splice(index, 1)
    }

    const addPresetMapping = (from: string, to: string) => {
      const exists = modelMappings.value.some((m) => m.from === from)
      if (exists) {
        appStore.showInfo(t('admin.accounts.mappingExists', { model: from }))
        return
      }
      modelMappings.value.push({ from, to, reasoning_effort: '' })
    }

    // Error code helpers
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

    const removeErrorCode = (code: number) => {
      const index = selectedErrorCodes.value.indexOf(code)
      if (index !== -1) {
        selectedErrorCodes.value.splice(index, 1)
      }
    }

    const buildModelMappingObject = (): Record<string, string> | null => {
      const mode =
        allowedModels.value.length > 0 && modelMappings.value.length > 0
          ? 'combined'
          : modelRestrictionMode.value
      return buildModelMappingPayload(mode, allowedModels.value, modelMappings.value)
    }

    const handleAllowedModelsUpdate = (models: string[]) => {
      allowedModels.value = models
      enableModelRestriction.value = true
    }

    const handleUpstreamModelsSynced = () => {
      enableModelRestriction.value = true
    }

    const applyModelReasoningEfforts = (
      credentials: Record<string, unknown>,
      modelMapping: Record<string, string>,
    ) => {
      if (modelRestrictionPlatform.value !== 'openai') return

      const configuredEfforts = buildModelReasoningEffortsObject(modelMappings.value)
      const reasoningEfforts = Object.fromEntries(
        Object.entries(configuredEfforts || {}).filter(([model]) => model in modelMapping),
      )
      credentials.model_reasoning_efforts = reasoningEfforts
    }

    const buildOpenAICompactModelMapping = (): Record<string, string> | null => {
      return buildModelMappingPayload('mapping', [], openAICompactModelMappings.value)
    }

    const buildUpdatePayload = (): Record<string, unknown> | null => {
      const updates: Record<string, unknown> = {}
      const credentials: Record<string, unknown> = {}
      let credentialsChanged = false
      const applyOpenAILongContextBilling =
        enableOpenAILongContextBilling.value && allOpenAIOAuth.value
      const ensureExtra = (): Record<string, unknown> => {
        if (!updates.extra) {
          updates.extra = {}
        }
        return updates.extra as Record<string, unknown>
      }

      if (enableProxy.value) {
        updates.proxy_id = proxyId.value ?? null
      }

      if (enableConcurrency.value) {
        updates.concurrency = concurrency.value
      }

      if (enableLoadFactor.value) {
        // 空值/NaN/0 时发送 0（后端约定 <= 0 表示清除）
        const lf = loadFactor.value
        updates.load_factor = lf != null && !Number.isNaN(lf) && lf > 0 ? lf : 0
      }

      if (enablePriority.value) {
        updates.priority = priority.value
      }

      if (enableRateMultiplier.value) {
        updates.rate_multiplier = rateMultiplier.value
      }

      if (enableStatus.value) {
        updates.status = status.value
      }

      if (enableGroups.value) {
        updates.group_ids = groupIds.value
      }

      if (enableBaseUrl.value) {
        const baseUrlValue = baseUrl.value.trim()
        if (baseUrlValue) {
          credentials.base_url = baseUrlValue
          credentialsChanged = true
        }
      }

      if (allOpenAIOAuth.value && enableOpenAIPassthrough.value) {
        const extra = ensureExtra()
        extra.openai_passthrough = openaiPassthroughEnabled.value
        if (!openaiPassthroughEnabled.value) {
          extra.openai_oauth_passthrough = false
        }
      }

      // 同时校验可见性：勾选后又改了目标筛选条件时，不应把该键写到非 OAuth 账号上
      if (enableOpenAIFlattenNamespaces.value && allOpenAIOAuthOnly.value) {
        const extra = ensureExtra()
        extra.openai_responses_flatten_namespaces = openaiFlattenNamespacesEnabled.value
      }

      if (applyOpenAILongContextBilling) {
        const extra = ensureExtra()
        extra.openai_long_context_billing_enabled = openAILongContextBillingEnabled.value
      }

      if (applyResetOptions.value && allOpenAIOAuthOnly.value)
        Object.assign(ensureExtra(), resetCreditExtra(resetOptions.value))
      if (enableOpenAIImageSizeTiers.value && allOpenAIOAuth.value) {
        // extra 按 JSONB 合并写入，不限档位用空列表覆盖旧值。
        ensureExtra()[OPENAI_IMAGE_SIZE_TIERS_EXTRA_KEY] =
          openAIImageSizeTiersPayload(openAIImageSizeTiers.value) ?? []
      }

      if (enableModelRestriction.value && !isOpenAIModelRestrictionDisabled.value) {
        if (isMixedPlatform.value) {
          appStore.showError(t('admin.accounts.bulkEdit.modelRestrictionSinglePlatform'))
          return null
        }
        // 空配置表示“支持所有模型”，需显式发送空对象以覆盖已有限制。
        const modelMapping = buildModelMappingObject() ?? {}
        credentials.model_mapping = modelMapping
        applyModelReasoningEfforts(credentials, modelMapping)
        credentialsChanged = true
      }

      if (!includesApiKey.value && enableCustomErrorCodes.value) {
        credentials.custom_error_codes_enabled = true
        credentials.custom_error_codes = [...selectedErrorCodes.value]
        credentialsChanged = true
      }

      if (enableInterceptWarmup.value) {
        credentials.intercept_warmup_requests = interceptWarmupRequests.value
        credentialsChanged = true
      }

      if (allOpenAIOAuth.value && enableOpenAIWSMode.value) {
        const extra = ensureExtra()
        extra.openai_oauth_responses_websockets_v2_mode = openaiOAuthResponsesWebSocketV2Mode.value
        extra.openai_oauth_responses_websockets_v2_enabled = isOpenAIWSModeEnabled(
          openaiOAuthResponsesWebSocketV2Mode.value,
        )
      }

      if (enableCodexCLIOnly.value) {
        const extra = ensureExtra()
        extra.codex_cli_only = codexCLIOnlyEnabled.value
      }

      // 子开关从属于 codex_cli_only：仅当同一次批量编辑也把父开关设为开启时才写入，
      // 与 Create/Edit 语义对齐，避免在父开关关闭的账号上写入无意义的孤立字段。
      if (enableCodexCLIOnlyAppServer.value && enableCodexCLIOnly.value && codexCLIOnlyEnabled.value) {
        const extra = ensureExtra()
        extra.codex_cli_only_allow_app_server = codexCLIOnlyAppServerEnabled.value
      }

      if (enableCodexFingerprintMode.value) {
        const extra = ensureExtra()
        // off = 默认值，清键即可；device/session/full 是显式 opt-in，必须落键（#5610）。
        if (codexFingerprintMode.value !== 'off') {
          extra.codex_fingerprint_mode = codexFingerprintMode.value
        } else {
          delete extra.codex_fingerprint_mode
        }
      }

      if (allOpenAIOAuth.value && enableOpenAICompactMode.value) {
        const extra = ensureExtra()
        extra.openai_compact_mode = openAICompactMode.value
      }

      if (allOpenAIOAuth.value && enableOpenAICompactModelMapping.value) {
        credentials.compact_model_mapping = buildOpenAICompactModelMapping() ?? {}
        credentialsChanged = true
      }

      // RPM limit settings (写入 extra 字段)
      if (enableRpmLimit.value) {
        const extra = ensureExtra()
        if (rpmLimitEnabled.value && bulkBaseRpm.value != null && bulkBaseRpm.value > 0) {
          extra.base_rpm = bulkBaseRpm.value
          extra.rpm_strategy = bulkRpmStrategy.value
          if (bulkRpmStickyBuffer.value != null && bulkRpmStickyBuffer.value > 0) {
            extra.rpm_sticky_buffer = bulkRpmStickyBuffer.value
          }
        } else {
          // 关闭 RPM 限制 - 设置 base_rpm 为 0，并用空值覆盖关联字段
          // 后端使用 JSONB || merge 语义，不会删除已有 key，
          // 所以必须显式发送空值来重置（后端读取时会 fallback 到默认值）
          extra.base_rpm = 0
          extra.rpm_strategy = ''
          extra.rpm_sticky_buffer = 0
        }
        updates.extra = extra
      }

      // UMQ mode（独立于 RPM 保存）
      if (userMsgQueueMode.value !== null) {
        const umqExtra = ensureExtra()
        umqExtra.user_msg_queue_mode = userMsgQueueMode.value // '' = 清除账号级覆盖
        umqExtra.user_msg_queue_enabled = false // 清理旧字段（JSONB merge）
      }

      if (credentialsChanged) {
        updates.credentials = credentials
      }

      return Object.keys(updates).length > 0 ? updates : null
    }

    const handleClose = () => {
      emit('close')
    }

    const handleSubmit = async () => {
      if (targetMode.value === 'selected' && props.accountIds.length === 0) {
        appStore.showError(t('admin.accounts.bulkEdit.noSelection'))
        return
      }

      const hasAnyFieldEnabled =
        enableBaseUrl.value ||
        (allOpenAIOAuth.value && enableOpenAIPassthrough.value) ||
        enableOpenAIFlattenNamespaces.value ||
        (enableOpenAILongContextBilling.value && allOpenAIOAuth.value) ||
        (applyResetOptions.value && allOpenAIOAuthOnly.value) ||
        (enableOpenAIImageSizeTiers.value && allOpenAIOAuth.value) ||
        enableModelRestriction.value ||
        (!includesApiKey.value && enableCustomErrorCodes.value) ||
        enableInterceptWarmup.value ||
        enableProxy.value ||
        enableConcurrency.value ||
        enableLoadFactor.value ||
        enablePriority.value ||
        enableRateMultiplier.value ||
        enableStatus.value ||
        enableGroups.value ||
        (allOpenAIOAuth.value && enableOpenAIWSMode.value) ||
        enableCodexCLIOnly.value ||
        enableCodexCLIOnlyAppServer.value ||
        enableCodexFingerprintMode.value ||
        (allOpenAIOAuth.value && enableOpenAICompactMode.value) ||
        (allOpenAIOAuth.value && enableOpenAICompactModelMapping.value) ||
        enableRpmLimit.value ||
        userMsgQueueMode.value !== null

      if (!hasAnyFieldEnabled) {
        appStore.showError(t('admin.accounts.bulkEdit.noFieldsSelected'))
        return
      }

      // base_url 现在也会作用于 Grok OAuth 订阅账号的转发端点；坏值会让请求期
      // 校验失败、账号请求全挂，因此保存前强制格式校验（与单账号编辑一致）。
      if (enableBaseUrl.value) {
        const trimmedBaseUrl = baseUrl.value.trim()
        if (trimmedBaseUrl && !/^https?:\/\//i.test(trimmedBaseUrl)) {
          appStore.showError(t('admin.accounts.grokCustomBaseUrl.invalid'))
          return
        }
      }

      const built = buildUpdatePayload()
      if (!built) {
        appStore.showError(t('admin.accounts.bulkEdit.noFieldsSelected'))
        return
      }

      await submitBulkUpdate(built)
    }

    const submitBulkUpdate = async (updates: Record<string, unknown>) => {
      submitting.value = true

      try {
        const res =
          targetMode.value === 'filtered' && props.target?.filters
            ? await adminAPI.accounts.bulkUpdate({
                filters: props.target.filters,
                ...updates,
              })
            : await adminAPI.accounts.bulkUpdate(props.accountIds, updates)
        const success = res.success || 0
        const failed = res.failed || 0
        const inherited = res.long_context_inherited_count || 0

        if (success > 0 && failed === 0) {
          if (inherited > 0) {
            appStore.showSuccess(
              t('admin.accounts.bulkEdit.successWithInherited', {
                count: success,
                inherited,
              }),
            )
          } else {
            appStore.showSuccess(t('admin.accounts.bulkEdit.success', { count: success }))
          }
        } else if (success > 0) {
          const key =
            inherited > 0
              ? 'admin.accounts.bulkEdit.partialSuccessWithInherited'
              : 'admin.accounts.bulkEdit.partialSuccess'
          appStore.showError(t(key, { success, failed, inherited }))
        } else {
          appStore.showError(t('admin.accounts.bulkEdit.failed'))
        }

        if (success > 0) {
          emit('updated')
          handleClose()
        }
      } catch (error: any) {
        if (error.reason === 'UPSTREAM_BILLING_RATE_SYNC_BULK_CONFLICT') {
          appStore.showError(
            t('admin.accounts.bulkEdit.rateSyncConflict', {
              count: error.metadata?.count ?? 1,
            }),
          )
        } else if (error.reason === 'OPENAI_LONG_CONTEXT_PARENT_REQUIRED') {
          appStore.showError(t('admin.accounts.bulkEdit.longContextParentRequired'))
        } else {
          appStore.showError(error.message || t('admin.accounts.bulkEdit.failed'))
          console.error('Error bulk updating accounts:', error)
        }
      } finally {
        submitting.value = false
      }
    }

    // Reset form when modal closes
    watch(
      () => props.show,
      (newShow) => {
        if (!newShow) {
          // Reset all enable flags
          enableBaseUrl.value = false
          enableModelRestriction.value = false
          enableCustomErrorCodes.value = false
          enableInterceptWarmup.value = false
          enableProxy.value = false
          enableConcurrency.value = false
          enableLoadFactor.value = false
          enablePriority.value = false
          enableRateMultiplier.value = false
          enableStatus.value = false
          enableGroups.value = false
          enableOpenAIPassthrough.value = false
          enableOpenAIFlattenNamespaces.value = false
          enableOpenAILongContextBilling.value = false
          applyResetOptions.value = false
          resetOptions.value = resetCreditOptions()
          enableOpenAIImageSizeTiers.value = false
          enableOpenAIWSMode.value = false
          enableCodexCLIOnly.value = false
          enableCodexCLIOnlyAppServer.value = false
          enableCodexFingerprintMode.value = false
          codexFingerprintMode.value = 'off'
          enableOpenAICompactMode.value = false
          enableOpenAICompactModelMapping.value = false
          enableRpmLimit.value = false

          // Reset all values
          baseUrl.value = ''
          openaiPassthroughEnabled.value = false
          openaiFlattenNamespacesEnabled.value = false
          openAILongContextBillingEnabled.value = false
          openAIImageSizeTiers.value = [...OPENAI_IMAGE_SIZE_TIERS]
          modelRestrictionMode.value = 'whitelist'
          allowedModels.value = []
          modelMappings.value = []
          selectedErrorCodes.value = []
          customErrorCodeInput.value = null
          interceptWarmupRequests.value = false
          proxyId.value = null
          concurrency.value = 1
          loadFactor.value = null
          priority.value = 1
          rateMultiplier.value = 1
          status.value = 'active'
          groupIds.value = []
          openaiOAuthResponsesWebSocketV2Mode.value = OPENAI_WS_MODE_OFF
          codexCLIOnlyEnabled.value = false
          codexCLIOnlyAppServerEnabled.value = false
          openAICompactMode.value = 'auto'
          openAICompactModelMappings.value = []
          rpmLimitEnabled.value = false
          bulkBaseRpm.value = null
          bulkRpmStrategy.value = 'tiered'
          bulkRpmStickyBuffer.value = null
          userMsgQueueMode.value = null
        }
      },
    )

    const $ = ui.bindings({
      t,
      handleClose,
      submitting,
      handleSubmit,
      targetMode,
      targetPreviewCount,
      targetSelectedPlatforms,
      isMixedPlatform,
      applyResetOptions,
      resetOptions,
      allOpenAIOAuthOnly,
      includesApiKey,
      enableOpenAIPassthrough,
      openaiPassthroughEnabled,
      enableOpenAIFlattenNamespaces,
      openaiFlattenNamespacesEnabled,
      enableOpenAILongContextBilling,
      openAILongContextBillingEnabled,
      enableOpenAIImageSizeTiers,
      openAIImageSizeTiers,
      enableBaseUrl,
      baseUrl,
      allTargetsGrok,
      enableModelRestriction,
      isOpenAIModelRestrictionDisabled,
      modelRestrictionMode,
      allowedModels,
      handleAllowedModelsUpdate,
      handleUpstreamModelsSynced,
      modelMappings,
      reasoningEffortOptions,
      modelRestrictionPlatform,
      removeModelMapping,
      addModelMapping,
      filteredPresets,
      addPresetMapping,
      enableCustomErrorCodes,
      commonErrorCodes,
      selectedErrorCodes,
      toggleErrorCode,
      addCustomErrorCode,
      customErrorCodeInput,
      removeErrorCode,
      enableInterceptWarmup,
      interceptWarmupRequests,
      enableProxy,
      proxyId,
      enableConcurrency,
      concurrency,
      enableLoadFactor,
      loadFactor,
      enablePriority,
      priority,
      enableRateMultiplier,
      rateMultiplier,
      enableStatus,
      statusOptions,
      status,
      enableOpenAIWSMode,
      openAIWSModeConcurrencyHintKey,
      openAIWSModeOptions,
      openaiOAuthResponsesWebSocketV2Mode,
      allOpenAIOAuth,
      enableCodexCLIOnly,
      codexCLIOnlyEnabled,
      enableCodexCLIOnlyAppServer,
      codexCLIOnlyAppServerEnabled,
      enableCodexFingerprintMode,
      codexFingerprintModeOptions,
      codexFingerprintMode,
      enableOpenAICompactMode,
      openAICompactModeOptions,
      openAICompactMode,
      enableOpenAICompactModelMapping,
      openAICompactModelMappings,
      removeOpenAICompactModelMapping,
      addOpenAICompactModelMapping,
      enableRpmLimit,
      rpmLimitEnabled,
      bulkBaseRpm,
      bulkRpmStrategy,
      bulkRpmStickyBuffer,
      umqModeOptions,
      userMsgQueueMode,
      allAnthropicOAuthOrSetupToken,
      enableGroups,
      groupIds,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.accounts.bulkEdit.title'),
          width: 'wide',
          onClose: $.handleClose,
          slots: {
            footer: () => (
              <div className="components-account-bulk-edit-account-modal__panel-26">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: '',
                      onClick: $.handleClose,
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'aria-busy': $.submitting,
                      type: 'submit',
                      form: 'bulk-edit-account-form',
                      disabled: $.submitting,
                      className: '',
                    })}
                  >
                    {
                      <LoadingButtonContent
                        {...ui.props({
                          loading: $.submitting,
                          loadingText: $.t('admin.accounts.bulkEdit.updating'),
                        })}
                      >
                        {ui.text($.t('admin.accounts.bulkEdit.submit'))}
                      </LoadingButtonContent>
                    }
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <form
            {...ui.dom({
              id: 'bulk-edit-account-form',
              className: 'components-account-bulk-edit-account-modal__form',
              onSubmit: ui.event(['prevent'], () => $.handleSubmit()),
            })}
          >
            {
              <div className="components-account-bulk-edit-account-modal__panel">
                {
                  <p className="components-account-bulk-edit-account-modal__description">
                    {
                      <svg
                        className="components-account-bulk-edit-account-modal__icon"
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
                    {ui.text(
                      $.t('admin.accounts.bulkEdit.selectionInfo', {
                        count:
                          $.targetMode === 'filtered' ? $.targetPreviewCount : ctx.props.accountIds.length,
                      }),
                    )}
                  </p>
                }
              </div>
            }
            {$.isMixedPlatform ? (
              <div className="components-account-bulk-edit-account-modal__panel-2">
                {
                  <p className="components-account-bulk-edit-account-modal__description-2">
                    {
                      <svg
                        className="components-account-bulk-edit-account-modal__icon"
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
                              d: 'M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z',
                            })}
                          />
                        }
                      </svg>
                    }{' '}
                    {ui.text(
                      $.t('admin.accounts.bulkEdit.mixedPlatformWarning', {
                        platforms: $.targetSelectedPlatforms.join(', '),
                      }),
                    )}
                  </p>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuthOnly ? (
              <div className="mb-4 grid gap-3">
                {
                  <label className="flex items-center gap-2">
                    {
                      <Toggle
                        {...ui.props({
                          modelValue: $.applyResetOptions,
                          onUpdateModelValue: ($next: any) => {
                            $.applyResetOptions = $next
                          },
                        })}
                      />
                    }
                    {ui.text($.t('admin.accounts.openai.bulkResetCredit'))}
                  </label>
                }
                {$.applyResetOptions ? (
                  <OpenAIResetCreditFields
                    {...ui.props({
                      modelValue: $.resetOptions,
                      onUpdateModelValue: ($next: any) => {
                        $.resetOptions = $next
                      },
                    })}
                  />
                ) : null}
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-5">
                        {
                          <label
                            id="bulk-edit-openai-passthrough-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-openai-passthrough-enabled"
                          >
                            {ui.text($.t('admin.accounts.openai.oauthPassthrough'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.openai.oauthPassthroughDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-passthrough-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-passthrough-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAIPassthrough,
                            ($next: any) => {
                              $.enableOpenAIPassthrough = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-passthrough-body',
                      className:
                        !$.enableOpenAIPassthrough && 'components-account-bulk-edit-account-modal__panel-27',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-openai-passthrough-label',
                    })}
                  >
                    {
                      <LiquidSwitch
                        id={'bulk-edit-openai-passthrough-toggle'}
                        checked={Boolean($.openaiPassthroughEnabled)}
                        onCheckedChange={(checked) => { $.openaiPassthroughEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuthOnly ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-5">
                        {
                          <label
                            id="bulk-edit-openai-flatten-namespaces-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-openai-flatten-namespaces-enabled"
                          >
                            {ui.text($.t('admin.accounts.openai.flattenNamespaces'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.openai.flattenNamespacesDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-flatten-namespaces-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-flatten-namespaces-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAIFlattenNamespaces,
                            ($next: any) => {
                              $.enableOpenAIFlattenNamespaces = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-flatten-namespaces-body',
                      className:
                        !$.enableOpenAIFlattenNamespaces &&
                        'components-account-bulk-edit-account-modal__panel-27',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-openai-flatten-namespaces-label',
                    })}
                  >
                    {
                      <LiquidSwitch
                        id={'bulk-edit-openai-flatten-namespaces-toggle'}
                        checked={Boolean($.openaiFlattenNamespacesEnabled)}
                        onCheckedChange={(checked) => { $.openaiFlattenNamespacesEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-6">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-7">
                        {
                          <label
                            id="bulk-edit-openai-long-context-billing-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-openai-long-context-billing-enabled"
                          >
                            {ui.text($.t('admin.accounts.openai.longContextBilling'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.openai.longContextBillingDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-long-context-billing-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-long-context-billing-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAILongContextBilling,
                            ($next: any) => {
                              $.enableOpenAILongContextBilling = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-long-context-billing-body',
                      className:
                        !$.enableOpenAILongContextBilling &&
                        'components-account-bulk-edit-account-modal__panel-27',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-openai-long-context-billing-label',
                    })}
                  >
                    {
                      <LiquidSwitch
                        data-testid={'bulk-edit-openai-long-context-billing-toggle'}
                        disabled={!$.enableOpenAILongContextBilling}
                        checked={Boolean($.openAILongContextBillingEnabled)}
                        onCheckedChange={(checked) => { $.openAILongContextBillingEnabled = checked }}
                      />
                    }
                  </div>
                }
                {
                  <p
                    className="components-account-bulk-edit-account-modal__description-4"
                    data-testid="bulk-edit-openai-long-context-shadow-hint"
                  >
                    {ui.text($.t('admin.accounts.bulkEdit.longContextShadowHint'))}
                  </p>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="border-t border-gray-200 pt-4 dark:border-dark-600">
                {
                  <div className="mb-3 flex items-center justify-between gap-4">
                    {
                      <label
                        id="bulk-edit-openai-image-size-tiers-label"
                        className="input-label mb-0"
                        htmlFor="bulk-edit-openai-image-size-tiers-enabled"
                      >
                        {ui.text($.t('admin.accounts.openai.imageSizeTiers'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-image-size-tiers-enabled',
                            'data-testid': 'bulk-edit-openai-image-size-tiers-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-image-size-tiers-body',
                            className: 'rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAIImageSizeTiers,
                            ($next: any) => {
                              $.enableOpenAIImageSizeTiers = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-image-size-tiers-body',
                      className: !$.enableOpenAIImageSizeTiers && 'pointer-events-none opacity-50',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-openai-image-size-tiers-label',
                    })}
                  >
                    {
                      <OpenAIImageSizeTiersField
                        {...ui.props({
                          disabled: !$.enableOpenAIImageSizeTiers,
                          hideLabel: true,
                          testIdPrefix: 'bulk-edit-openai-image-size-tier',
                          modelValue: $.openAIImageSizeTiers,
                          onUpdateModelValue: ($next: any) => {
                            $.openAIImageSizeTiers = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-base-url-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-base-url-enabled"
                      >
                        {ui.text($.t('admin.accounts.baseUrl'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-base-url-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-base-url',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableBaseUrl,
                            ($next: any) => {
                              $.enableBaseUrl = $next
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
                  <LiquidInput
                    {...ui.dom(
                      {
                        id: 'bulk-edit-base-url',
                        type: 'text',
                        disabled: !$.enableBaseUrl,
                        className: [
                          'input',
                          !$.enableBaseUrl && 'components-account-bulk-edit-account-modal__field-3',
                        ],
                        placeholder: $.t('admin.accounts.bulkEdit.baseUrlPlaceholder'),
                        'aria-labelledby': 'bulk-edit-base-url-label',
                      },
                      ui.control(
                        'input',
                        'text',
                        $.baseUrl,
                        ($next: any) => {
                          $.baseUrl = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
                {$.allTargetsGrok ? (
                  <GrokBaseUrlPresets
                    {...ui.props({
                      className: 'components-account-bulk-edit-account-modal__grok-base-url-presets',
                      onSelect: ($event: any) => {
                        $.baseUrl = $event
                        $.enableBaseUrl = true
                      },
                    })}
                  />
                ) : null}
                {<p className="input-hint">{ui.text($.t('admin.accounts.bulkEdit.baseUrlNotice'))}</p>}
              </div>
            }
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-model-restriction-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-model-restriction-enabled"
                      >
                        {ui.text($.t('admin.accounts.modelRestriction'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-model-restriction-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-model-restriction-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableModelRestriction,
                            ($next: any) => {
                              $.enableModelRestriction = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-model-restriction-body',
                      className:
                        !$.enableModelRestriction && 'components-account-bulk-edit-account-modal__panel-27',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-model-restriction-label',
                    })}
                  >
                    {$.isOpenAIModelRestrictionDisabled ? (
                      <div className="components-account-bulk-edit-account-modal__panel-8">
                        {
                          <p className="components-account-bulk-edit-account-modal__description-5">
                            {ui.text($.t('admin.accounts.openai.modelRestrictionDisabledByPassthrough'))}
                          </p>
                        }
                      </div>
                    ) : (
                      <>
                        {$.isMixedPlatform ? (
                          <p className="input-hint">
                            {ui.text($.t('admin.accounts.bulkEdit.modelRestrictionSinglePlatform'))}
                          </p>
                        ) : null}
                        {
                          <div className="components-account-bulk-edit-account-modal__panel-9">
                            {
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  type: 'button',
                                  className: [
                                    'components-account-bulk-edit-account-modal__action-8',
                                    $.modelRestrictionMode === 'whitelist'
                                      ? 'components-account-bulk-edit-account-modal__action-9'
                                      : 'components-account-bulk-edit-account-modal__action-10',
                                  ],
                                  onClick: () => {
                                    $.modelRestrictionMode = 'whitelist'
                                  },
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-bulk-edit-account-modal__icon-2"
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
                                  className: [
                                    'components-account-bulk-edit-account-modal__action-8',
                                    $.modelRestrictionMode === 'mapping'
                                      ? 'components-account-bulk-edit-account-modal__action-11'
                                      : 'components-account-bulk-edit-account-modal__action-10',
                                  ],
                                  onClick: () => {
                                    $.modelRestrictionMode = 'mapping'
                                  },
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-bulk-edit-account-modal__icon-2"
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
                              <div className="components-account-bulk-edit-account-modal__panel-10">
                                {
                                  <p className="components-account-bulk-edit-account-modal__description-6">
                                    {
                                      <svg
                                        className="components-account-bulk-edit-account-modal__icon-3"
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
                                    {ui.text($.t('admin.accounts.selectAllowedModels'))}
                                  </p>
                                }
                              </div>
                            }
                            {
                              <ModelWhitelistSelector
                                {...ui.props({
                                  modelValue: $.allowedModels,
                                  platforms: $.targetSelectedPlatforms,
                                  accountId: ctx.props.upstreamAccountId,
                                  accountType: $.includesApiKey ? 'apikey' : ctx.props.upstreamAccountType,
                                  syncPlatform: ctx.props.upstreamAccountPlatform,
                                  onUpdateModelValue: $.handleAllowedModelsUpdate,
                                  onUpstreamSynced: $.handleUpstreamModelsSynced,
                                })}
                              />
                            }
                            {
                              <p className="components-account-bulk-edit-account-modal__description-7">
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
                              <div className="components-account-bulk-edit-account-modal__panel-11">
                                {
                                  <p className="components-account-bulk-edit-account-modal__description-8">
                                    {
                                      <svg
                                        className="components-account-bulk-edit-account-modal__icon-3"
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
                              <div className="components-account-bulk-edit-account-modal__panel-12">
                                {ui.list($.modelMappings, (mapping, index) => (
                                  <div
                                    key={index}
                                    className="components-account-bulk-edit-account-modal__panel-13"
                                  >
                                    {
                                      <LiquidInput
                                        {...ui.dom(
                                          {
                                            type: 'text',
                                            className:
                                              'components-account-bulk-edit-account-modal__panel-7 input',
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
                                        className="components-account-bulk-edit-account-modal__icon-4"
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
                                              'components-account-bulk-edit-account-modal__panel-7 input',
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
                                    {$.modelRestrictionPlatform === 'openai' ? (
                                      <Select
                                        {...ui.props({
                                          options: $.reasoningEffortOptions,
                                          placeholder: $.t('admin.accounts.reasoningEffortFollowRequest'),
                                          'aria-label': $.t('admin.accounts.reasoningEffort'),
                                          searchable: false,
                                          clearable: true,
                                          className: 'components-account-bulk-edit-account-modal__panel-7',
                                          modelValue: mapping.reasoning_effort,
                                          onUpdateModelValue: ($next: any) => {
                                            mapping.reasoning_effort = $next
                                          },
                                        })}
                                      />
                                    ) : null}
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          className: 'components-account-bulk-edit-account-modal__action',
                                          onClick: () => {
                                            $.removeModelMapping(index)
                                          },
                                        })}
                                      >
                                        {
                                          <svg
                                            className="components-account-bulk-edit-account-modal__icon-5"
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
                                  className: 'components-account-bulk-edit-account-modal__action-2',
                                  onClick: $.addModelMapping,
                                })}
                              >
                                {
                                  <svg
                                    className="components-account-bulk-edit-account-modal__icon-3"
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
                              <div className="components-account-bulk-edit-account-modal__panel-14">
                                {ui.list($.filteredPresets, (preset) => (
                                  <LiquidButton
                                    key={preset.label}
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      className: [
                                        'components-account-bulk-edit-account-modal__action-12',
                                        preset.color,
                                      ],
                                      onClick: () => {
                                        $.addPresetMapping(preset.from, preset.to)
                                      },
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
              </div>
            }
            {!$.includesApiKey && (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <div>
                        {
                          <label
                            id="bulk-edit-custom-error-codes-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-custom-error-codes-enabled"
                          >
                            {ui.text($.t('admin.accounts.customErrorCodes'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.customErrorCodesHint'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-custom-error-codes-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-custom-error-codes-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableCustomErrorCodes,
                            ($next: any) => {
                              $.enableCustomErrorCodes = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {$.enableCustomErrorCodes ? (
                  <div
                    id="bulk-edit-custom-error-codes-body"
                    className="components-account-bulk-edit-account-modal__panel-15"
                  >
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-8">
                        {
                          <p className="components-account-bulk-edit-account-modal__description-5">
                            {
                              <Icon
                                {...ui.props({
                                  name: 'exclamationTriangle',
                                  size: 'sm',
                                  className: 'components-account-bulk-edit-account-modal__icon-6',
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
                      <div className="components-account-bulk-edit-account-modal__panel-14">
                        {ui.list($.commonErrorCodes, (code) => (
                          <LiquidButton
                            key={code.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: [
                                'components-account-bulk-edit-account-modal__action-13',
                                $.selectedErrorCodes.includes(code.value)
                                  ? 'components-account-bulk-edit-account-modal__action-14'
                                  : 'components-account-bulk-edit-account-modal__action-10',
                              ],
                              onClick: () => {
                                $.toggleErrorCode(code.value)
                              },
                            })}
                          >
                            {ui.text(code.value)} {ui.text(code.label)}
                          </LiquidButton>
                        ))}
                      </div>
                    }
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-13">
                        {
                          <LiquidInput
                            {...ui.dom(
                              {
                                id: 'bulk-edit-custom-error-code-input',
                                type: 'number',
                                min: '100',
                                max: '599',
                                className: 'components-account-bulk-edit-account-modal__panel-7 input',
                                placeholder: $.t('admin.accounts.enterErrorCode'),
                                'aria-labelledby': 'bulk-edit-custom-error-codes-label',
                                onKeyUp: ui.event(['enter'], $.addCustomErrorCode),
                              },
                              ui.control(
                                'input',
                                'number',
                                $.customErrorCodeInput,
                                ($next: any) => {
                                  $.customErrorCodeInput = $next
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
                              variant: 'outline',
                              type: 'button',
                              className:
                                'components-account-bulk-edit-account-modal__action-3',
                              onClick: $.addCustomErrorCode,
                            })}
                          >
                            {
                              <svg
                                className="components-account-bulk-edit-account-modal__icon-5"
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
                      <div className="components-account-bulk-edit-account-modal__panel-16">
                        {ui.list(
                          $.selectedErrorCodes.sort((a, b) => a - b),
                          (code) => (
                            <span key={code} className="components-account-bulk-edit-account-modal__text">
                              {ui.text(code)}{' '}
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'components-account-bulk-edit-account-modal__action-4',
                                    onClick: () => {
                                      $.removeErrorCode(code)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: 'x',
                                        size: 'xs',
                                        className: 'components-account-bulk-edit-account-modal__icon-7',
                                        strokeWidth: 2,
                                      })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </span>
                          ),
                        )}
                        {$.selectedErrorCodes.length === 0 ? (
                          <span className="components-account-bulk-edit-account-modal__text-2">
                            {ui.text($.t('admin.accounts.noneSelectedUsesDefault'))}
                          </span>
                        ) : null}
                      </div>
                    }
                  </div>
                ) : null}
              </div>
            )}
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-17">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-5">
                        {
                          <label
                            id="bulk-edit-intercept-warmup-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-intercept-warmup-enabled"
                          >
                            {ui.text($.t('admin.accounts.interceptWarmupRequests'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.interceptWarmupRequestsDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-intercept-warmup-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-intercept-warmup-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableInterceptWarmup,
                            ($next: any) => {
                              $.enableInterceptWarmup = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                  </div>
                }
                {$.enableInterceptWarmup ? (
                  <div
                    id="bulk-edit-intercept-warmup-body"
                    className="components-account-bulk-edit-account-modal__panel-18"
                  >
                    {
                      <LiquidSwitch
                        checked={Boolean($.interceptWarmupRequests)}
                        onCheckedChange={(checked) => { $.interceptWarmupRequests = checked }}
                      />
                    }
                  </div>
                ) : null}
              </div>
            }
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-proxy-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-proxy-enabled"
                      >
                        {ui.text($.t('admin.accounts.proxy'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-proxy-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-proxy-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableProxy,
                            ($next: any) => {
                              $.enableProxy = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-proxy-body',
                      className: !$.enableProxy && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <ProxySelector
                        {...ui.props({
                          proxies: ctx.props.proxies,
                          'aria-labelledby': 'bulk-edit-proxy-label',
                          modelValue: $.proxyId,
                          onUpdateModelValue: ($next: any) => {
                            $.proxyId = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
            {
              <div className="components-account-bulk-edit-account-modal__panel-21">
                {
                  <div>
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-4">
                        {
                          <label
                            id="bulk-edit-concurrency-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-concurrency-enabled"
                          >
                            {ui.text($.t('admin.accounts.concurrency'))}
                          </label>
                        }
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                id: 'bulk-edit-concurrency-enabled',
                                type: 'checkbox',
                                'aria-controls': 'bulk-edit-concurrency',
                                className: 'components-account-bulk-edit-account-modal__field',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enableConcurrency,
                                ($next: any) => {
                                  $.enableConcurrency = $next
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
                      <LiquidInput
                        {...ui.dom(
                          {
                            id: 'bulk-edit-concurrency',
                            type: 'number',
                            min: '1',
                            disabled: !$.enableConcurrency,
                            className: [
                              'input',
                              !$.enableConcurrency && 'components-account-bulk-edit-account-modal__field-3',
                            ],
                            'aria-labelledby': 'bulk-edit-concurrency-label',
                            onInput: () => {
                              $.concurrency = Math.max(1, $.concurrency || 1)
                            },
                          },
                          ui.control(
                            'input',
                            'number',
                            $.concurrency,
                            ($next: any) => {
                              $.concurrency = $next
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
                      <div className="components-account-bulk-edit-account-modal__panel-4">
                        {
                          <label
                            id="bulk-edit-load-factor-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-load-factor-enabled"
                          >
                            {ui.text($.t('admin.accounts.loadFactor'))}
                          </label>
                        }
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                id: 'bulk-edit-load-factor-enabled',
                                type: 'checkbox',
                                'aria-controls': 'bulk-edit-load-factor',
                                className: 'components-account-bulk-edit-account-modal__field',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enableLoadFactor,
                                ($next: any) => {
                                  $.enableLoadFactor = $next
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
                      <LiquidInput
                        {...ui.dom(
                          {
                            id: 'bulk-edit-load-factor',
                            type: 'number',
                            min: '1',
                            disabled: !$.enableLoadFactor,
                            className: [
                              'input',
                              !$.enableLoadFactor && 'components-account-bulk-edit-account-modal__field-3',
                            ],
                            'aria-labelledby': 'bulk-edit-load-factor-label',
                            onInput: () => {
                              $.loadFactor = $.loadFactor && $.loadFactor >= 1 ? $.loadFactor : null
                            },
                          },
                          ui.control(
                            'input',
                            'number',
                            $.loadFactor,
                            ($next: any) => {
                              $.loadFactor = $next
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
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-4">
                        {
                          <label
                            id="bulk-edit-priority-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-priority-enabled"
                          >
                            {ui.text($.t('admin.accounts.priority'))}
                          </label>
                        }
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                id: 'bulk-edit-priority-enabled',
                                type: 'checkbox',
                                'aria-controls': 'bulk-edit-priority',
                                className: 'components-account-bulk-edit-account-modal__field',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enablePriority,
                                ($next: any) => {
                                  $.enablePriority = $next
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
                      <LiquidInput
                        {...ui.dom(
                          {
                            id: 'bulk-edit-priority',
                            type: 'number',
                            min: '1',
                            disabled: !$.enablePriority,
                            className: [
                              'input',
                              !$.enablePriority && 'components-account-bulk-edit-account-modal__field-3',
                            ],
                            'aria-labelledby': 'bulk-edit-priority-label',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.priority,
                            ($next: any) => {
                              $.priority = $next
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
                      <div className="components-account-bulk-edit-account-modal__panel-4">
                        {
                          <label
                            id="bulk-edit-rate-multiplier-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-rate-multiplier-enabled"
                          >
                            {ui.text($.t('admin.accounts.billingRateMultiplier'))}
                          </label>
                        }
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                id: 'bulk-edit-rate-multiplier-enabled',
                                type: 'checkbox',
                                'aria-controls': 'bulk-edit-rate-multiplier',
                                className: 'components-account-bulk-edit-account-modal__field',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enableRateMultiplier,
                                ($next: any) => {
                                  $.enableRateMultiplier = $next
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
                      <LiquidInput
                        {...ui.dom(
                          {
                            id: 'bulk-edit-rate-multiplier',
                            type: 'number',
                            min: '0',
                            step: '0.01',
                            disabled: !$.enableRateMultiplier,
                            className: [
                              'input',
                              !$.enableRateMultiplier &&
                                'components-account-bulk-edit-account-modal__field-3',
                            ],
                            'aria-labelledby': 'bulk-edit-rate-multiplier-label',
                          },
                          ui.control(
                            'input',
                            'number',
                            $.rateMultiplier,
                            ($next: any) => {
                              $.rateMultiplier = $next
                            },
                            ['number'],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {<p className="input-hint">{ui.text($.t('admin.accounts.billingRateMultiplierHint'))}</p>}
                    {$.enableRateMultiplier ? (
                      <p
                        className="components-account-bulk-edit-account-modal__description-10"
                        data-testid="bulk-rate-sync-warning"
                      >
                        {
                          <Icon
                            {...ui.props({
                              name: 'exclamationTriangle',
                              size: 'xs',
                              className: 'components-account-bulk-edit-account-modal__icon-8',
                            })}
                          />
                        }
                        {<span>{ui.text($.t('admin.accounts.bulkEdit.rateSyncWarning'))}</span>}
                      </p>
                    ) : null}
                  </div>
                }
              </div>
            }
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-status-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-status-enabled"
                      >
                        {ui.text($.t('common.status'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-status-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-status',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableStatus,
                            ($next: any) => {
                              $.enableStatus = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-status',
                      className: !$.enableStatus && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <Select
                        {...ui.props({
                          options: $.statusOptions,
                          'aria-labelledby': 'bulk-edit-status-label',
                          modelValue: $.status,
                          onUpdateModelValue: ($next: any) => {
                            $.status = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-openai-ws-mode-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-openai-ws-mode-enabled"
                      >
                        {ui.text($.t('admin.accounts.openai.wsMode'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-ws-mode-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-ws-mode',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAIWSMode,
                            ($next: any) => {
                              $.enableOpenAIWSMode = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-ws-mode',
                      className:
                        !$.enableOpenAIWSMode && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <p className="components-account-bulk-edit-account-modal__description-11">
                        {ui.text($.t('admin.accounts.openai.wsModeDesc'))}
                      </p>
                    }
                    {
                      <p className="components-account-bulk-edit-account-modal__description-11">
                        {ui.text($.t($.openAIWSModeConcurrencyHintKey))}
                      </p>
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-testid': 'bulk-edit-openai-ws-mode-select',
                          options: $.openAIWSModeOptions,
                          'aria-labelledby': 'bulk-edit-openai-ws-mode-label',
                          modelValue: $.openaiOAuthResponsesWebSocketV2Mode,
                          onUpdateModelValue: ($next: any) => {
                            $.openaiOAuthResponsesWebSocketV2Mode = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-openai-codex-cli-only-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-openai-codex-cli-only-enabled"
                      >
                        {ui.text($.t('admin.accounts.openai.codexCLIOnly'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-codex-cli-only-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-codex-cli-only',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableCodexCLIOnly,
                            ($next: any) => {
                              $.enableCodexCLIOnly = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-codex-cli-only',
                      className:
                        !$.enableCodexCLIOnly && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <p className="components-account-bulk-edit-account-modal__description-11">
                        {ui.text($.t('admin.accounts.openai.codexCLIOnlyDesc'))}
                      </p>
                    }
                    {
                      <LiquidSwitch
                        id={'bulk-edit-openai-codex-cli-only-toggle'}
                        checked={Boolean($.codexCLIOnlyEnabled)}
                        onCheckedChange={(checked) => { $.codexCLIOnlyEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-openai-codex-app-server-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-openai-codex-app-server-enabled"
                      >
                        {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServer'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-codex-app-server-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-codex-app-server',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableCodexCLIOnlyAppServer,
                            ($next: any) => {
                              $.enableCodexCLIOnlyAppServer = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-codex-app-server',
                      className:
                        !$.enableCodexCLIOnlyAppServer &&
                        'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <p className="components-account-bulk-edit-account-modal__description-11">
                        {ui.text($.t('admin.accounts.openai.codexCLIOnlyAppServerDesc'))}
                      </p>
                    }
                    {
                      <LiquidSwitch
                        id={'bulk-edit-openai-codex-app-server-toggle'}
                        checked={Boolean($.codexCLIOnlyAppServerEnabled)}
                        onCheckedChange={(checked) => { $.codexCLIOnlyAppServerEnabled = checked }}
                      />
                    }
                  </div>
                }
              </div>
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label className="components-account-bulk-edit-account-modal__label input-label">
                        {ui.text($.t('admin.accounts.openai.codexFingerprintMode'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            type: 'checkbox',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableCodexFingerprintMode,
                            ($next: any) => {
                              $.enableCodexFingerprintMode = $next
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
                  <div
                    {...ui.dom({
                      className:
                        !$.enableCodexFingerprintMode &&
                        'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <p className="components-account-bulk-edit-account-modal__description-12">
                        {ui.text($.t('admin.accounts.openai.codexFingerprintModeDesc'))}
                      </p>
                    }
                    {
                      <Select
                        {...ui.props({
                          'data-testid': 'bulk-codex-fingerprint-mode-select',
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
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-5">
                        {
                          <label
                            id="bulk-edit-openai-compact-mode-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-openai-compact-mode-enabled"
                          >
                            {ui.text($.t('admin.accounts.openai.compactMode'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.openai.compactModeDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-compact-mode-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-compact-mode',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAICompactMode,
                            ($next: any) => {
                              $.enableOpenAICompactMode = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-compact-mode',
                      className:
                        !$.enableOpenAICompactMode && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <Select
                        {...ui.props({
                          'data-testid': 'bulk-edit-openai-compact-mode-select',
                          options: $.openAICompactModeOptions,
                          'aria-labelledby': 'bulk-edit-openai-compact-mode-label',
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
            ) : null}
            {$.allOpenAIOAuth ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-5">
                        {
                          <label
                            id="bulk-edit-openai-compact-model-mapping-label"
                            className="components-account-bulk-edit-account-modal__label input-label"
                            htmlFor="bulk-edit-openai-compact-model-mapping-enabled"
                          >
                            {ui.text($.t('admin.accounts.openai.compactModelMapping'))}
                          </label>
                        }
                        {
                          <p className="components-account-bulk-edit-account-modal__description-3">
                            {ui.text($.t('admin.accounts.openai.compactModelMappingDesc'))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-openai-compact-model-mapping-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-openai-compact-model-mapping',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableOpenAICompactModelMapping,
                            ($next: any) => {
                              $.enableOpenAICompactModelMapping = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-openai-compact-model-mapping',
                      className:
                        !$.enableOpenAICompactModelMapping &&
                        'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {$.openAICompactModelMappings.length > 0 ? (
                      <div className="components-account-bulk-edit-account-modal__panel-12">
                        {ui.list($.openAICompactModelMappings, (mapping, index) => (
                          <div key={index} className="components-account-bulk-edit-account-modal__panel-13">
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-bulk-edit-account-modal__panel-7 input',
                                    placeholder: $.t('admin.accounts.fromModel'),
                                    'data-testid': 'bulk-edit-openai-compact-model-mapping-input',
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
                              <span className="components-account-bulk-edit-account-modal__text-4">
                                {'→'}
                              </span>
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'components-account-bulk-edit-account-modal__panel-7 input',
                                    placeholder: $.t('admin.accounts.toModel'),
                                    'data-testid': 'bulk-edit-openai-compact-model-mapping-input',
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
                                  className: 'components-account-bulk-edit-account-modal__action',
                                  onClick: () => {
                                    $.removeOpenAICompactModelMapping(index)
                                  },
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
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-account-bulk-edit-account-modal__action-2',
                          'data-testid': 'bulk-edit-openai-compact-model-mapping-add',
                          onClick: $.addOpenAICompactModelMapping,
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
            {$.allAnthropicOAuthOrSetupToken ? (
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-rpm-limit-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-rpm-limit-enabled"
                      >
                        {ui.text($.t('admin.accounts.quotaControl.rpmLimit.label'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-rpm-limit-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-rpm-limit-body',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableRpmLimit,
                            ($next: any) => {
                              $.enableRpmLimit = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-rpm-limit-body',
                      className: !$.enableRpmLimit && 'components-account-bulk-edit-account-modal__panel-27',
                      role: 'group',
                      'aria-labelledby': 'bulk-edit-rpm-limit-label',
                    })}
                  >
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-4">
                        {
                          <span className="components-account-bulk-edit-account-modal__text-5">
                            {ui.text($.t('admin.accounts.quotaControl.rpmLimit.hint'))}
                          </span>
                        }
                        {
                          <LiquidSwitch
                            checked={Boolean($.rpmLimitEnabled)}
                            onCheckedChange={(checked) => { $.rpmLimitEnabled = checked }}
                          />
                        }
                      </div>
                    }
                    {$.rpmLimitEnabled ? (
                      <div className="components-account-bulk-edit-account-modal__panel-15">
                        {
                          <div>
                            {
                              <label className="components-account-bulk-edit-account-modal__label-3 input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.baseRpm'))}
                              </label>
                            }
                            {
                              <LiquidInput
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
                                    $.bulkBaseRpm,
                                    ($next: any) => {
                                      $.bulkBaseRpm = $next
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
                              <label className="components-account-bulk-edit-account-modal__label-3 input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.strategy'))}
                              </label>
                            }
                            {
                              <div className="components-account-bulk-edit-account-modal__panel-23">
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.bulkRpmStrategy = 'tiered'
                                      },
                                      className: [
                                        'components-account-bulk-edit-account-modal__action-15',
                                        $.bulkRpmStrategy === 'tiered'
                                          ? 'components-account-bulk-edit-account-modal__action-9'
                                          : 'components-account-bulk-edit-account-modal__action-10',
                                      ],
                                    })}
                                  >
                                    {ui.text($.t('admin.accounts.quotaControl.rpmLimit.strategyTiered'))}
                                  </LiquidButton>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      onClick: () => {
                                        $.bulkRpmStrategy = 'sticky_exempt'
                                      },
                                      className: [
                                        'components-account-bulk-edit-account-modal__action-15',
                                        $.bulkRpmStrategy === 'sticky_exempt'
                                          ? 'components-account-bulk-edit-account-modal__action-9'
                                          : 'components-account-bulk-edit-account-modal__action-10',
                                      ],
                                    })}
                                  >
                                    {ui.text(
                                      $.t('admin.accounts.quotaControl.rpmLimit.strategyStickyExempt'),
                                    )}
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        }
                        {$.bulkRpmStrategy === 'tiered' ? (
                          <div>
                            {
                              <label className="components-account-bulk-edit-account-modal__label-3 input-label">
                                {ui.text($.t('admin.accounts.quotaControl.rpmLimit.stickyBuffer'))}
                              </label>
                            }
                            {
                              <LiquidInput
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
                                    $.bulkRpmStickyBuffer,
                                    ($next: any) => {
                                      $.bulkRpmStickyBuffer = $next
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
                  </div>
                }
                {
                  <div className="components-account-bulk-edit-account-modal__panel-24">
                    {
                      <label className="input-label">
                        {ui.text($.t('admin.accounts.quotaControl.rpmLimit.userMsgQueue'))}
                      </label>
                    }
                    {
                      <p className="components-account-bulk-edit-account-modal__description-14">
                        {ui.text($.t('admin.accounts.quotaControl.rpmLimit.userMsgQueueHint'))}
                      </p>
                    }
                    {
                      <div className="components-account-bulk-edit-account-modal__panel-25">
                        {ui.list($.umqModeOptions, (opt) => (
                          <LiquidButton
                            key={opt.value}
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              onClick: () => {
                                $.userMsgQueueMode = $.userMsgQueueMode === opt.value ? null : opt.value
                              },
                              className: [
                                'components-account-bulk-edit-account-modal__action-16',
                                $.userMsgQueueMode === opt.value
                                  ? 'components-account-bulk-edit-account-modal__action-17'
                                  : 'components-account-bulk-edit-account-modal__action-18',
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
            ) : null}
            {
              <div className="components-account-bulk-edit-account-modal__panel-3">
                {
                  <div className="components-account-bulk-edit-account-modal__panel-4">
                    {
                      <label
                        id="bulk-edit-groups-label"
                        className="components-account-bulk-edit-account-modal__label input-label"
                        htmlFor="bulk-edit-groups-enabled"
                      >
                        {ui.text($.t('nav.groups'))}
                      </label>
                    }
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            id: 'bulk-edit-groups-enabled',
                            type: 'checkbox',
                            'aria-controls': 'bulk-edit-groups',
                            className: 'components-account-bulk-edit-account-modal__field',
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.enableGroups,
                            ($next: any) => {
                              $.enableGroups = $next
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
                  <div
                    {...ui.dom({
                      id: 'bulk-edit-groups',
                      className: !$.enableGroups && 'components-account-bulk-edit-account-modal__panel-27',
                    })}
                  >
                    {
                      <GroupSelector
                        {...ui.props({
                          groups: ctx.props.groups,
                          'aria-labelledby': 'bulk-edit-groups-label',
                          modelValue: $.groupIds,
                          onUpdateModelValue: ($next: any) => {
                            $.groupIds = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
              </div>
            }
          </form>
        }
      </BaseDialog>
    )
  },
)
