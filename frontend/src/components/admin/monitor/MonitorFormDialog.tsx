import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, reactive, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { adminAPI } from '@/api/admin'
import { keysAPI } from '@/api/keys'
import { userGroupsAPI } from '@/api/groups'
import type {
  BodyOverrideMode,
  ChannelMonitor,
  CreateParams,
  APIMode,
  CheckMode,
  Provider,
  UpdateParams,
} from '@/api/admin/channelMonitor'
import type { ChannelMonitorTemplate } from '@/api/admin/channelMonitorTemplate'
import type { ApiKey } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Toggle from '@/components/common/Toggle'
import Select from '@/components/common/Select'
import ModelTagInput from '@/components/admin/channel/ModelTagInput'
import { getPlatformTextClass } from '@/components/admin/channel/types'
import MonitorKeyPickerDialog from '@/components/admin/monitor/MonitorKeyPickerDialog'
import MonitorAdvancedRequestConfig from '@/components/admin/monitor/MonitorAdvancedRequestConfig'
import ProviderIcon from '@/components/user/monitor/ProviderIcon'
import { useChannelMonitorFormat } from '@/composables/useChannelMonitorFormat'
import {
  PROVIDER_OPENAI,
  API_MODE_CHAT_COMPLETIONS,
  API_MODE_RESPONSES,
  CHECK_MODE_PROBE,
  CHECK_MODE_QUOTA,
  CHECK_MODE_QUOTA_PROBE,
  DEFAULT_INTERVAL_SECONDS,
} from '@/constants/channelMonitor'

import * as ui from '@/ui/view'

export default ui.view('MonitorFormDialog', ['show', 'monitor'], ['onClose', 'onSaved'], ['show'], (ctx) => {
  const props = ctx.inputs<{
    show: boolean
    monitor: ChannelMonitor | null
  }>()

  const emit = ctx.events<{
    (e: 'close'): void
    (e: 'saved'): void
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()
  const { providerPickerClass } = useChannelMonitorFormat()

  // System-configured default interval for new monitors. Falls back to the static
  // constant when public settings haven't loaded yet or store the legacy 0 value.
  const systemDefaultInterval = computed<number>(() => {
    const configured = appStore.cachedPublicSettings?.channel_monitor_default_interval_seconds
    return configured && configured > 0 ? configured : DEFAULT_INTERVAL_SECONDS
  })

  // editing is true when we have an existing monitor
  const editing = computed<ChannelMonitor | null>(() => props.monitor)

  const submitting = ref(false)

  // API key picker
  const showKeyPicker = ref(false)
  const myKeysLoading = ref(false)
  const myActiveKeys = ref<ApiKey[]>([])
  const userGroupRates = ref<Record<string, number>>({})

  interface MonitorForm {
    name: string
    provider: Provider
    api_mode: APIMode
    check_mode: CheckMode
    account_id: string | null
    endpoint: string
    api_key: string
    primary_model: string
    extra_models: string[]
    group_name: string
    interval_seconds: number
    jitter_seconds: number
    enabled: boolean
    // 高级设置快照
    template_id: string | null
    extra_headers: Record<string, string>
    body_override_mode: BodyOverrideMode
    body_override: Record<string, unknown> | null
  }

  const form = reactive<MonitorForm>({
    name: '',
    provider: PROVIDER_OPENAI,
    api_mode: API_MODE_CHAT_COMPLETIONS,
    check_mode: CHECK_MODE_PROBE,
    account_id: null,
    endpoint: '',
    api_key: '',
    primary_model: '',
    extra_models: [],
    group_name: '',
    interval_seconds: systemDefaultInterval.value,
    jitter_seconds: 0,
    enabled: true,
    template_id: null,
    extra_headers: {},
    body_override_mode: 'off',
    body_override: null,
  })

  // quota / quota_probe 需要关联账号；probe / quota_probe 需要探活字段。
  const usesQuotaMode = computed(() => form.check_mode !== CHECK_MODE_PROBE)
  const usesProbePart = computed(() => form.check_mode !== CHECK_MODE_QUOTA)

  // jitter 上限与后端校验一致：interval - jitter 不得低于最小检测间隔 15 秒。
  const maxJitterSeconds = computed<number>(() => Math.max(0, (form.interval_seconds || 0) - 15))

  let suppressFormWatchers = false

  // 可用模板列表（进入 dialog 时一次性拉取 cache；按 provider / api mode 过滤）。
  const templatesCache = ref<ChannelMonitorTemplate[]>([])
  const templatesLoading = ref(false)

  const templateOptions = computed(() => {
    const items = templatesCache.value.filter((t) => {
      if (t.provider !== form.provider) return false
      if (form.provider !== PROVIDER_OPENAI) return true
      return normalizeAPIMode(t.api_mode) === form.api_mode
    })
    return [
      { value: '', label: t('admin.channelMonitor.templateField.none') },
      ...items.map((t) => ({ value: String(t.id), label: templateOptionLabel(t) })),
    ]
  })

  async function loadTemplates() {
    if (templatesCache.value.length > 0) return
    templatesLoading.value = true
    try {
      const { items } = await adminAPI.channelMonitorTemplate.list()
      templatesCache.value = items
    } catch (err: unknown) {
      // 模板拉取失败不阻塞监控表单，用户可以不选模板
      console.warn('load monitor templates failed', err)
    } finally {
      templatesLoading.value = false
    }
  }

  // 模板下拉绑定：UUID 与 Select 的 string value 保持一致。
  const templateSelectValue = computed<string>({
    get: () => (form.template_id == null ? '' : String(form.template_id)),
    set: (raw: string) => {
      if (raw === '') {
        form.template_id = null
        return
      }
      const id = raw.trim()
      if (!id) return
      form.template_id = id
      // 应用模板 = 拷贝快照
      const tpl = templatesCache.value.find((t) => t.id === id)
      if (tpl) {
        suppressFormWatchers = true
        form.api_mode = normalizeAPIMode(tpl.api_mode)
        form.template_id = id
        form.extra_headers = { ...(tpl.extra_headers || {}) }
        form.body_override_mode = tpl.body_override_mode
        form.body_override = tpl.body_override ? { ...tpl.body_override } : null
        suppressFormWatchers = false
      }
    },
  })

  const apiModeOptions = computed<{ value: APIMode; label: string; hint: string }[]>(() => [
    {
      value: API_MODE_CHAT_COMPLETIONS,
      label: t('admin.channelMonitor.form.apiModeChatCompletions'),
      hint: t('admin.channelMonitor.form.apiModeChatCompletionsHint'),
    },
    {
      value: API_MODE_RESPONSES,
      label: t('admin.channelMonitor.form.apiModeResponses'),
      hint: t('admin.channelMonitor.form.apiModeResponsesHint'),
    },
  ])

  function normalizeAPIMode(mode: APIMode | undefined | null): APIMode {
    return mode === API_MODE_RESPONSES ? API_MODE_RESPONSES : API_MODE_CHAT_COMPLETIONS
  }

  function apiModeButtonClass(mode: APIMode): string {
    const active = form.api_mode === mode
    if (active) {
      return 'components-admin-monitor-monitor-form-dialog__state'
    }
    return 'components-admin-monitor-monitor-form-dialog__state-2'
  }

  function templateOptionLabel(tpl: ChannelMonitorTemplate): string {
    if (tpl.provider !== PROVIDER_OPENAI) return tpl.name
    const labelKey =
      normalizeAPIMode(tpl.api_mode) === API_MODE_RESPONSES
        ? 'admin.channelMonitor.form.apiModeResponses'
        : 'admin.channelMonitor.form.apiModeChatCompletions'
    return `${tpl.name} · ${t(labelKey)}`
  }

  function clearRequestSnapshot() {
    form.template_id = null
    form.extra_headers = {}
    form.body_override_mode = 'off'
    form.body_override = null
  }

  interface ProviderOption {
    value: Provider
    label: string
  }

  const providerOptions = computed<ProviderOption[]>(() => [
    { value: PROVIDER_OPENAI, label: t('monitorCommon.providers.openai') },
  ])

  interface CheckModeOption {
    value: CheckMode
    label: string
    hint: string
    disabled: boolean
  }

  const checkModeOptions = computed<CheckModeOption[]>(() => [
    {
      value: CHECK_MODE_PROBE,
      label: t('admin.channelMonitor.form.checkModeProbe'),
      hint: t('admin.channelMonitor.form.checkModeProbeHint'),
      disabled: false,
    },
    {
      value: CHECK_MODE_QUOTA,
      label: t('admin.channelMonitor.form.checkModeQuota'),
      hint: t('admin.channelMonitor.form.checkModeQuotaHint'),
      disabled: false,
    },
    {
      value: CHECK_MODE_QUOTA_PROBE,
      label: t('admin.channelMonitor.form.checkModeQuotaProbe'),
      hint: t('admin.channelMonitor.form.checkModeQuotaProbeHint'),
      disabled: false,
    },
  ])

  function checkModeButtonClass(mode: CheckMode): string {
    const active = form.check_mode === mode
    if (active) {
      return 'components-admin-monitor-monitor-form-dialog__state'
    }
    return 'components-admin-monitor-monitor-form-dialog__state-2'
  }

  function selectCheckMode(mode: CheckMode) {
    if (checkModeOptions.value.find((opt) => opt.value === mode)?.disabled) return
    form.check_mode = mode
    if (!usesQuotaMode.value) form.account_id = null
  }

  // --- 关联账号选择器 ---

  interface LinkedAccount {
    id: string
    name: string
  }

  const linkedAccounts = ref<LinkedAccount[]>([])
  const accountsLoading = ref(false)
  // 当前搜索词（用于空态文案区分「平台无账号」与「搜索无命中」）。
  const accountSearchQuery = ref('')
  // 已绑定账号回填失败（getById 失败或平台失配）时提示用户重新选择。
  const accountHydrationFailed = ref(false)
  // 固定选项：已绑定/已选中但不在当前结果页里的账号，保证搜索后 label 仍可见。
  const pinnedAccount = ref<LinkedAccount | null>(null)
  let accountSearchSeq = 0
  let accountSearchAbort: AbortController | null = null
  const hydrationAttempted = new Set<string>()

  const accountOptions = computed(() => {
    const opts = linkedAccounts.value.map((a) => ({
      value: String(a.id),
      label: `${a.name} (#${a.id})`,
    }))
    const pinned = pinnedAccount.value
    if (pinned && !linkedAccounts.value.some((a) => a.id === pinned.id)) {
      opts.unshift({ value: String(pinned.id), label: `${pinned.name} (#${pinned.id})` })
    }
    return opts
  })

  // Select 组件与 UUID 都使用 string。
  const accountSelectValue = computed<string>({
    get: () => (form.account_id == null ? '' : String(form.account_id)),
    set: (raw: string) => {
      if (raw === '') {
        form.account_id = null
        pinnedAccount.value = null
        accountHydrationFailed.value = false
        return
      }
      const id = raw.trim()
      if (id) {
        form.account_id = id
        pinnedAccount.value = linkedAccounts.value.find((a) => a.id === id) ?? pinnedAccount.value
      }
    },
  })

  // 服务端搜索当前 provider 平台的账号（支持关键字，避免大分页截断取不齐）。
  // seq + abort 防止快速切换 provider / 连续输入时乱序响应覆盖新结果。
  // 失败不阻塞表单：下拉为空 + 空态提示。
  async function loadLinkedAccounts(search = '') {
    if (!usesQuotaMode.value || !props.show) return
    accountSearchQuery.value = search
    const seq = ++accountSearchSeq
    accountSearchAbort?.abort()
    const controller = new AbortController()
    accountSearchAbort = controller
    accountsLoading.value = true
    try {
      const res = await adminAPI.accounts.list(
        1,
        50,
        { platform: form.provider, ...(search ? { search } : {}) },
        { signal: controller.signal },
      )
      if (seq !== accountSearchSeq) return
      linkedAccounts.value = (res.items || []).map((a) => ({ id: a.id, name: a.name }))
      await ensureSelectedAccountHydrated()
    } catch (err: unknown) {
      if (controller.signal.aborted) return
      console.warn('load linked accounts failed', err)
      if (!search) linkedAccounts.value = []
    } finally {
      if (seq === accountSearchSeq) accountsLoading.value = false
    }
  }

  // 编辑已有 quota 监控时，已绑定账号可能不在搜索结果第一页：用 getById
  // 回填为固定选项，绑定不因分页截断而丢失。仅当账号确实无法加载或平台
  // 失配时才清空绑定（带可见提示），否则绑定只在用户显式切换 provider 时清空。
  async function ensureSelectedAccountHydrated() {
    const id = form.account_id
    if (id == null || !usesQuotaMode.value) return
    if (linkedAccounts.value.some((a) => a.id === id) || pinnedAccount.value?.id === id) return
    if (hydrationAttempted.has(id)) return
    hydrationAttempted.add(id)
    try {
      const account = await adminAPI.accounts.getById(id)
      if (form.account_id !== id) return
      if (String(account.platform) !== form.provider) {
        form.account_id = null
        pinnedAccount.value = null
        accountHydrationFailed.value = true
        return
      }
      pinnedAccount.value = { id: account.id, name: account.name }
    } catch {
      if (form.account_id === id) {
        form.account_id = null
        pinnedAccount.value = null
        accountHydrationFailed.value = true
      }
    }
  }

  function onAccountSearch(query: string) {
    void loadLinkedAccounts(query)
  }

  watch(
    () => [props.show, form.provider, form.check_mode] as const,
    ([show, provider], prev) => {
      const [prevShow, prevProvider] = prev ?? []
      if (!show) {
        accountSearchAbort?.abort()
        return
      }
      // 弹窗重开 / provider 真正变化时重置回填状态（check_mode 变化不重置，
      // 避免 probe↔quota 切换时无谓地重拉列表）。
      if (show !== prevShow || provider !== prevProvider) {
        hydrationAttempted.clear()
        accountHydrationFailed.value = false
        pinnedAccount.value = null
      }
      void loadLinkedAccounts()
    },
    { immediate: true },
  )

  watch(
    () => form.api_mode,
    () => {
      if (suppressFormWatchers) return
      if (form.provider === PROVIDER_OPENAI) {
        clearRequestSnapshot()
      }
    },
    { flush: 'sync' },
  )

  function resetForm() {
    suppressFormWatchers = true
    form.name = ''
    form.provider = PROVIDER_OPENAI
    form.api_mode = API_MODE_CHAT_COMPLETIONS
    form.check_mode = CHECK_MODE_PROBE
    form.account_id = null
    pinnedAccount.value = null
    accountHydrationFailed.value = false
    form.endpoint = ''
    form.api_key = ''
    form.primary_model = ''
    form.extra_models = []
    form.group_name = ''
    form.interval_seconds = systemDefaultInterval.value
    form.jitter_seconds = 0
    form.enabled = true
    form.template_id = null
    form.extra_headers = {}
    form.body_override_mode = 'off'
    form.body_override = null
    suppressFormWatchers = false
  }

  function loadFromMonitor(m: ChannelMonitor) {
    suppressFormWatchers = true
    form.name = m.name
    form.api_mode = normalizeAPIMode(m.api_mode)
    form.check_mode = m.check_mode || CHECK_MODE_PROBE
    form.account_id = m.account_id ?? null
    form.endpoint = m.endpoint
    form.api_key = ''
    form.primary_model = m.primary_model
    form.extra_models = [...(m.extra_models || [])]
    form.group_name = m.group_name || ''
    form.interval_seconds = m.interval_seconds || systemDefaultInterval.value
    form.jitter_seconds = m.jitter_seconds || 0
    form.enabled = m.enabled
    form.template_id = m.template_id ?? null
    form.extra_headers = { ...(m.extra_headers || {}) }
    form.body_override_mode = m.body_override_mode || 'off'
    form.body_override = m.body_override ? { ...m.body_override } : null
    suppressFormWatchers = false
  }

  // Re-sync form whenever the dialog is opened or the target monitor changes.
  // 同时拉取模板列表（cache 过的话一次性返回）。
  watch(
    () => [props.show, props.monitor] as const,
    ([show, m]) => {
      if (!show) return
      if (m && m.provider !== PROVIDER_OPENAI) {
        resetForm()
        emit('close')
        return
      }
      void loadTemplates()
      if (m) loadFromMonitor(m)
      else resetForm()
    },
    { immediate: true },
  )

  function useCurrentDomain() {
    form.endpoint = window.location.origin
  }

  async function openMyKeyPicker() {
    showKeyPicker.value = true
    if (myActiveKeys.value.length > 0) return
    myKeysLoading.value = true
    try {
      const [res, rates] = await Promise.all([
        keysAPI.list(1, 100, { status: 'active' }),
        userGroupsAPI.getUserGroupRates(),
      ])
      const items = res.items || []
      const now = Date.now()
      myActiveKeys.value = items.filter((k) => {
        if (k.status !== 'active') return false
        if (!k.expires_at) return true
        return new Date(k.expires_at).getTime() > now
      })
      userGroupRates.value = rates
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('admin.channelMonitor.form.noActiveKey')))
    } finally {
      myKeysLoading.value = false
    }
  }

  function pickMyKey(k: ApiKey) {
    form.api_key = k.key
    showKeyPicker.value = false
  }

  function buildPayload(): CreateParams {
    return {
      name: form.name.trim(),
      provider: form.provider,
      api_mode: form.provider === PROVIDER_OPENAI ? form.api_mode : API_MODE_CHAT_COMPLETIONS,
      check_mode: form.check_mode,
      account_id: usesQuotaMode.value ? form.account_id : null,
      endpoint: usesProbePart.value ? form.endpoint.trim() : '',
      api_key: usesProbePart.value ? form.api_key.trim() : '',
      primary_model: usesProbePart.value ? form.primary_model.trim() : 'quota',
      extra_models: usesProbePart.value ? form.extra_models : [],
      group_name: form.group_name.trim(),
      enabled: form.enabled,
      interval_seconds: form.interval_seconds,
      jitter_seconds: form.jitter_seconds || 0,
      template_id: usesProbePart.value ? form.template_id : null,
      extra_headers: form.extra_headers,
      body_override_mode: form.body_override_mode,
      body_override: form.body_override,
    }
  }

  async function handleSubmit() {
    if (submitting.value || (props.monitor && props.monitor.provider !== PROVIDER_OPENAI)) return
    if (!form.name.trim()) {
      appStore.showError(t('admin.channelMonitor.nameRequired'))
      return
    }
    if (usesQuotaMode.value && form.account_id == null) {
      appStore.showError(t('admin.channelMonitor.linkedAccountRequired'))
      return
    }
    if (usesProbePart.value && !form.primary_model.trim()) {
      appStore.showError(t('admin.channelMonitor.primaryModelRequired'))
      return
    }

    submitting.value = true
    try {
      const target = editing.value
      if (target) {
        const { api_key, ...rest } = buildPayload()
        const req: UpdateParams = { ...rest }
        // Only send api_key if user typed a new value
        if (api_key) req.api_key = api_key
        // template_id=null 用 clear_template=true 明确告诉后端清空（pointer 语义）
        if (usesProbePart.value && form.template_id == null) {
          req.clear_template = true
          delete req.template_id
        }
        await adminAPI.channelMonitor.update(target.id, req)
        appStore.showSuccess(t('admin.channelMonitor.updateSuccess'))
      } else {
        await adminAPI.channelMonitor.create(buildPayload())
        appStore.showSuccess(t('admin.channelMonitor.createSuccess'))
      }
      emit('saved')
      emit('close')
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    } finally {
      submitting.value = false
    }
  }

  const $ = ui.bindings({
    editing,
    t,
    submitting,
    handleSubmit,
    form,
    checkModeOptions,
    checkModeButtonClass,
    selectCheckMode,
    providerOptions,
    providerPickerClass,
    accountOptions,
    accountsLoading,
    onAccountSearch,
    accountSelectValue,
    PROVIDER_OPENAI,
    accountHydrationFailed,
    accountSearchQuery,
    usesQuotaMode,
    apiModeOptions,
    apiModeButtonClass,
    usesProbePart,
    useCurrentDomain,
    openMyKeyPicker,
    getPlatformTextClass,
    maxJitterSeconds,
    templateOptions,
    templateSelectValue,
    showKeyPicker,
    myKeysLoading,
    myActiveKeys,
    userGroupRates,
    pickMyKey,
  })
  return () => (
    <>
      {
        <BaseDialog
          {...ui.props({
            show: ctx.props.show,
            title: $.editing
              ? $.t('admin.channelMonitor.editTitle')
              : $.t('admin.channelMonitor.createTitle'),
            width: 'wide',
            onClose: () => {
              ctx.emit('close')
            },
            slots: {
              footer: () => (
                <div className="components-admin-monitor-monitor-form-dialog__panel-8">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: () => {
                          ctx.emit('close')
                        },
                        type: 'button',
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'submit',
                        form: 'channel-monitor-form',
                        disabled: $.submitting,
                        className: '',
                      })}
                    >
                      {ui.text(
                        $.submitting
                          ? $.t('common.submitting')
                          : $.editing
                            ? $.t('common.update')
                            : $.t('common.create'),
                      )}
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
                id: 'channel-monitor-form',
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'components-admin-monitor-monitor-form-dialog__form',
              })}
            >
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.name'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          required: true,
                          className: 'input',
                          placeholder: $.t('admin.channelMonitor.form.namePlaceholder'),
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
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.checkMode'))}
                    </label>
                  }
                  {
                    <div
                      className="components-admin-monitor-monitor-form-dialog__panel"
                      data-testid="monitor-check-mode"
                    >
                      {ui.list($.checkModeOptions, (opt) => (
                        <LiquidButton
                          key={opt.value}
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            'data-testid': `monitor-check-mode-${opt.value}`,
                            'aria-pressed': $.form.check_mode === opt.value,
                            disabled: opt.disabled,
                            className: [
                              'components-admin-monitor-monitor-form-dialog__action',
                              $.checkModeButtonClass(opt.value),
                            ],
                            onClick: () => {
                              $.selectCheckMode(opt.value)
                            },
                          })}
                        >
                          {
                            <span className="components-admin-monitor-monitor-form-dialog__text-2">
                              {ui.text(opt.label)}
                            </span>
                          }
                          {
                            <span className="components-admin-monitor-monitor-form-dialog__text-3">
                              {ui.text(opt.hint)}
                            </span>
                          }
                        </LiquidButton>
                      ))}
                    </div>
                  }
                </div>
              }
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.provider'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <div className="components-admin-monitor-monitor-form-dialog__panel-2">
                      {ui.list($.providerOptions, (opt) => (
                        <LiquidButton
                          key={opt.value}
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            'data-testid': `monitor-provider-${opt.value}`,
                            'aria-pressed': $.form.provider === opt.value,
                            className: [
                              'components-admin-monitor-monitor-form-dialog__action-2',
                              $.providerPickerClass(opt.value, $.form.provider === opt.value),
                            ],
                          })}
                        >
                          {<ProviderIcon {...ui.props({ provider: opt.value, size: 18 })} />}
                          {<span>{ui.text(opt.label)}</span>}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                </div>
              }
              {$.usesQuotaMode ? (
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.linkedAccount'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <div data-testid="monitor-linked-account">
                      {
                        <Select
                          {...ui.props({
                            options: $.accountOptions,
                            placeholder: $.t('admin.channelMonitor.form.linkedAccountPlaceholder'),
                            remote: true,
                            loading: $.accountsLoading,
                            onSearch: $.onAccountSearch,
                            modelValue: $.accountSelectValue,
                            onUpdateModelValue: ($next: any) => {
                              $.accountSelectValue = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <p className="components-admin-monitor-monitor-form-dialog__description">
                      {ui.text($.t('admin.channelMonitor.form.linkedAccountHint'))}
                    </p>
                  }
                  {$.form.provider === $.PROVIDER_OPENAI ? (
                    <p className="components-admin-monitor-monitor-form-dialog__description-2">
                      {ui.text($.t('admin.channelMonitor.form.openAIQuotaProbeHint'))}
                    </p>
                  ) : null}
                  {$.accountHydrationFailed ? (
                    <p className="components-admin-monitor-monitor-form-dialog__description-2">
                      {ui.text($.t('admin.channelMonitor.form.linkedAccountMissing'))}
                    </p>
                  ) : null}
                  {$.accountOptions.length === 0 && !$.accountsLoading && !$.accountSearchQuery ? (
                    <p className="components-admin-monitor-monitor-form-dialog__description-2">
                      {ui.text($.t('admin.channelMonitor.form.linkedAccountEmpty'))}
                    </p>
                  ) : null}
                </div>
              ) : null}
              {$.form.provider === $.PROVIDER_OPENAI && $.usesProbePart ? (
                <div className="components-admin-monitor-monitor-form-dialog__panel-3">
                  {<label className="input-label">{ui.text($.t('admin.channelMonitor.form.apiMode'))}</label>}
                  {
                    <div className="components-admin-monitor-monitor-form-dialog__panel-4">
                      {ui.list($.apiModeOptions, (opt) => (
                        <LiquidButton
                          key={opt.value}
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            'aria-pressed': $.form.api_mode === opt.value,
                            className: [
                              'components-admin-monitor-monitor-form-dialog__action-3',
                              $.apiModeButtonClass(opt.value),
                            ],
                            onClick: () => {
                              $.form.api_mode = opt.value
                            },
                          })}
                        >
                          {
                            <span className="components-admin-monitor-monitor-form-dialog__text-2">
                              {ui.text(opt.label)}
                            </span>
                          }
                          {
                            <span className="components-admin-monitor-monitor-form-dialog__text-3">
                              {ui.text(opt.hint)}
                            </span>
                          }
                        </LiquidButton>
                      ))}
                    </div>
                  }
                </div>
              ) : null}
              {$.usesProbePart ? (
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.endpoint'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <div className="components-admin-monitor-monitor-form-dialog__panel-5">
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-testid': 'monitor-endpoint',
                              type: 'text',
                              required: true,
                              className: 'components-admin-monitor-monitor-form-dialog__field input',
                              placeholder: $.t('admin.channelMonitor.form.endpointPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.form.endpoint,
                              ($next: any) => {
                                $.form.endpoint = $next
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
                            onClick: $.useCurrentDomain,
                            className:
                              'components-admin-monitor-monitor-form-dialog__action-4',
                          })}
                        >
                          {ui.text($.t('admin.channelMonitor.form.useCurrentDomain'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.usesProbePart ? (
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.apiKey'))}
                      {!$.editing ? (
                        <span className="components-admin-monitor-monitor-form-dialog__text">{' *'}</span>
                      ) : null}
                    </label>
                  }
                  {
                    <div className="components-admin-monitor-monitor-form-dialog__panel-5">
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              type: 'password',
                              required: !$.editing,
                              className: 'components-admin-monitor-monitor-form-dialog__field input',
                              placeholder: $.editing
                                ? $.t('admin.channelMonitor.form.apiKeyEditPlaceholder')
                                : $.t('admin.channelMonitor.form.apiKeyPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.form.api_key,
                              ($next: any) => {
                                $.form.api_key = $next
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
                            onClick: $.openMyKeyPicker,
                            className:
                              'components-admin-monitor-monitor-form-dialog__action-4',
                          })}
                        >
                          {ui.text($.t('admin.channelMonitor.form.useMyKey'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.editing && $.editing.api_key_masked ? (
                    <p className="components-admin-monitor-monitor-form-dialog__description">
                      {ui.text($.editing.api_key_masked)}
                    </p>
                  ) : null}
                </div>
              ) : null}
              {$.usesProbePart ? (
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.primaryModel'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-testid': 'monitor-primary-model',
                          type: 'text',
                          required: true,
                          className: [
                            'components-admin-monitor-monitor-form-dialog__field-2 input',
                            $.getPlatformTextClass($.form.provider),
                          ],
                          placeholder: $.t('admin.channelMonitor.form.primaryModelPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.form.primary_model,
                          ($next: any) => {
                            $.form.primary_model = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              ) : null}
              {$.usesProbePart ? (
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.extraModels'))}
                    </label>
                  }
                  {
                    <ModelTagInput
                      {...ui.props({
                        models: $.form.extra_models,
                        platform: $.form.provider,
                        placeholder: $.t('admin.channelMonitor.form.extraModelsPlaceholder'),
                        onUpdateModels: ($event: any) => {
                          $.form.extra_models = $event
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.groupName'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('admin.channelMonitor.form.groupNamePlaceholder'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.form.group_name,
                          ($next: any) => {
                            $.form.group_name = $next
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
                      {ui.text($.t('admin.channelMonitor.form.intervalSeconds'))}{' '}
                      {<span className="components-admin-monitor-monitor-form-dialog__text">{'*'}</span>}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', min: '15', max: '3600', required: true, className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.form.interval_seconds,
                          ($next: any) => {
                            $.form.interval_seconds = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p className="components-admin-monitor-monitor-form-dialog__description">
                      {ui.text($.t('admin.channelMonitor.form.intervalSecondsHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.channelMonitor.form.jitterSeconds'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        { type: 'number', min: '0', max: $.maxJitterSeconds, className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.form.jitter_seconds,
                          ($next: any) => {
                            $.form.jitter_seconds = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p className="components-admin-monitor-monitor-form-dialog__description">
                      {ui.text($.t('admin.channelMonitor.form.jitterSecondsHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="components-admin-monitor-monitor-form-dialog__panel-6">
                  {
                    <label className="components-admin-monitor-monitor-form-dialog__label input-label">
                      {ui.text($.t('admin.channelMonitor.form.enabled'))}
                    </label>
                  }
                  {
                    <Toggle
                      {...ui.props({
                        modelValue: $.form.enabled,
                        onUpdateModelValue: ($next: any) => {
                          $.form.enabled = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {$.usesProbePart ? (
                <details className="components-admin-monitor-monitor-form-dialog__details">
                  {
                    <summary className="components-admin-monitor-monitor-form-dialog__summary">
                      {ui.text($.t('admin.channelMonitor.advanced.section'))}
                    </summary>
                  }
                  {
                    <p className="components-admin-monitor-monitor-form-dialog__description">
                      {ui.text($.t('admin.channelMonitor.advanced.sectionHint'))}
                    </p>
                  }
                  {
                    <div className="components-admin-monitor-monitor-form-dialog__panel-7">
                      {
                        <div>
                          {
                            <label className="input-label">
                              {ui.text($.t('admin.channelMonitor.templateField.label'))}
                            </label>
                          }
                          {
                            <Select
                              {...ui.props({
                                options: $.templateOptions,
                                placeholder: $.t('admin.channelMonitor.templateField.placeholder'),
                                modelValue: $.templateSelectValue,
                                onUpdateModelValue: ($next: any) => {
                                  $.templateSelectValue = $next
                                },
                              })}
                            />
                          }
                          {
                            <p className="components-admin-monitor-monitor-form-dialog__description">
                              {ui.text($.t('admin.channelMonitor.templateField.applyHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <MonitorAdvancedRequestConfig
                          {...ui.props({
                            provider: $.form.provider,
                            apiMode: $.form.api_mode,
                            extraHeaders: $.form.extra_headers,
                            bodyOverrideMode: $.form.body_override_mode,
                            bodyOverride: $.form.body_override,
                            onUpdateExtraHeaders: ($event: any) => {
                              $.form.extra_headers = $event
                            },
                            onUpdateBodyOverrideMode: ($event: any) => {
                              $.form.body_override_mode = $event
                            },
                            onUpdateBodyOverride: ($event: any) => {
                              $.form.body_override = $event
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </details>
              ) : null}
            </form>
          }
        </BaseDialog>
      }
      {
        <MonitorKeyPickerDialog
          {...ui.props({
            show: $.showKeyPicker,
            loading: $.myKeysLoading,
            keys: $.myActiveKeys,
            provider: $.form.provider,
            userGroupRates: $.userGroupRates,
            onClose: () => {
              $.showKeyPicker = false
            },
            onPick: $.pickMyKey,
          })}
        />
      }
    </>
  )
})
