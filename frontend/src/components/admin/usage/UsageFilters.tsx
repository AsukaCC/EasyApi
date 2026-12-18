import { LiquidButton } from '@/components/liquid'
import { ref, onMounted, onUnmounted, toRef, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import Select, { type SelectOption } from '@/components/common/Select'
import { COMMON_ERROR_STATUS_CODES } from '@/utils/errorBadges'
import type { SimpleApiKey, SimpleUser } from '@/api/admin/usage'

import * as ui from '@/ui/view'

export default ui.view(
  'UsageFilters',
  ['modelValue', 'exporting', 'startDate', 'endDate', 'showActions', 'mode', 'flat', 'apiBasePath'],
  ['onUpdateModelValue', 'onChange', 'onRefresh', 'onReset', 'onExport', 'onCleanup'],
  ['exporting'],
  (ctx) => {
    type ModelValue = Record<string, any>

    interface Props {
      modelValue: ModelValue
      exporting: boolean
      startDate: string
      endDate: string
      showActions?: boolean
      modelOptions?: string[]
      /**
       * errors 模式:隐藏用量专属字段/按钮,显示错误类型+状态码(错误请求 tab 用)
       * ranking 模式:同 usage 但隐藏清理/导出按钮(用户排行 tab 用)
       */
      mode?: 'usage' | 'errors' | 'ranking'
      /** 嵌入统一卡片内使用：去掉自身卡片外观 */
      flat?: boolean
      /** Base path for role-scoped user and API key lookup endpoints. */
      apiBasePath?: string
    }

    const props = ctx.defaults<Props>({
      showActions: true,
      mode: 'usage',
      flat: false,
      apiBasePath: '/admin/usage',
    })
    const emit = ctx.emit

    const { t } = useI18n()
    const filters = toRef(props, 'modelValue')

    const userSearchRef = ref<HTMLElement | null>(null)
    const apiKeySearchRef = ref<HTMLElement | null>(null)
    const accountSearchRef = ref<HTMLElement | null>(null)

    const userKeyword = ref('')
    const userResults = ref<SimpleUser[]>([])
    const showUserDropdown = ref(false)
    let userSearchTimeout: ReturnType<typeof setTimeout> | null = null
    let userSearchSequence = 0

    const apiKeyKeyword = ref('')
    const apiKeyResults = ref<SimpleApiKey[]>([])
    const showApiKeyDropdown = ref(false)
    let apiKeySearchTimeout: ReturnType<typeof setTimeout> | null = null

    interface SimpleAccount {
      id: string
      name: string
    }
    const accountKeyword = ref('')
    const accountResults = ref<SimpleAccount[]>([])
    const showAccountDropdown = ref(false)
    let accountSearchTimeout: ReturnType<typeof setTimeout> | null = null

    const modelOptions = computed<SelectOption[]>(() => [
      { value: null, label: t('admin.usage.allModels') },
      ...(props.modelOptions ?? []).map((m) => ({ value: m, label: m })),
    ])
    const groupOptions = ref<SelectOption[]>([{ value: null, label: t('admin.usage.allGroups') }])

    const requestTypeOptions = ref<SelectOption[]>([
      { value: null, label: t('admin.usage.allTypes') },
      { value: 'test', label: t('usage.testRequest') },
      { value: 'ws_v2', label: t('usage.ws') },
      { value: 'live', label: t('usage.live') },
      { value: 'stream', label: t('usage.stream') },
      { value: 'sync', label: t('usage.sync') },
      { value: 'cyber', label: t('usage.cyber') },
    ])

    const compactionOptions = computed<SelectOption[]>(() => [
      { value: null, label: t('usage.allCompactionTypes') },
      { value: true, label: t('usage.compactionOnly') },
    ])

    const billingTypeOptions = ref<SelectOption[]>([
      { value: null, label: t('admin.usage.allBillingTypes') },
      { value: 0, label: t('admin.usage.billingTypeBalance') },
      { value: 1, label: t('admin.usage.billingTypeSubscription') },
    ])

    // 错误类型对应后端 phase 参数(与错误表"类型"徽章同语义)
    const errorPhaseOptions = computed<SelectOption[]>(() => [
      { value: null, label: t('admin.usage.allTypes') },
      { value: 'upstream', label: t('admin.ops.errorLog.typeUpstream') },
      { value: 'account_auth', label: t('admin.ops.errorLog.typeAccountAuth') },
      { value: 'request', label: t('admin.ops.errorLog.typeRequest') },
      { value: 'auth', label: t('admin.ops.errorLog.typeAuth') },
      { value: 'routing', label: t('admin.ops.errorLog.typeRouting') },
      { value: 'internal', label: t('admin.ops.errorLog.typeInternal') },
    ])

    // 分类码同用户端 /usage 错误筛选;"other" 无法反查为过滤条件,刻意不列
    const errorCategoryCodes = [
      'auth',
      'rate_limit',
      'quota',
      'invalid_request',
      'service_unavailable',
      'upstream',
      'internal',
      'cyber',
    ]

    const errorCategoryOptions = computed<SelectOption[]>(() => [
      { value: null, label: t('usage.errors.allCategories') },
      ...errorCategoryCodes.map((c) => ({ value: c, label: t('usage.errors.categories.' + c) })),
    ])

    const statusCodeOptions = computed<SelectOption[]>(() => [
      { value: null, label: t('usage.errors.allStatuses') },
      ...COMMON_ERROR_STATUS_CODES.map((c) => ({ value: c, label: String(c) })),
    ])

    const billingModeOptions = ref<SelectOption[]>([
      { value: null, label: t('admin.usage.allBillingModes') },
      { value: 'token', label: t('admin.usage.billingModeToken') },
      { value: 'per_request', label: t('admin.usage.billingModePerRequest') },
      { value: 'image', label: t('admin.usage.billingModeImage') },
      { value: 'video', label: t('admin.usage.billingModeVideo') },
    ])

    const upstreamModelMismatchOptions = ref<SelectOption[]>([
      { value: null, label: t('admin.usage.allUpstreamModelAudit') },
      { value: true, label: t('admin.usage.upstreamModelMismatchOnly') },
      { value: false, label: t('admin.usage.upstreamModelMatchedOnly') },
    ])

    const emitChange = () => emit('change')

    const clearPendingUserSearch = () => {
      if (userSearchTimeout) {
        clearTimeout(userSearchTimeout)
        userSearchTimeout = null
      }
      userSearchSequence += 1
    }

    const debounceUserSearch = () => {
      clearPendingUserSearch()
      const query = userKeyword.value.trim()
      if (!query) {
        userResults.value = []
        return
      }

      const sequence = userSearchSequence
      userSearchTimeout = setTimeout(async () => {
        userSearchTimeout = null
        try {
          const results = await adminAPI.usage.searchUsers(query, {
            basePath: `${props.apiBasePath}/search-users`,
          })
          if (sequence === userSearchSequence) {
            userResults.value = results.sort((a, b) => Number(a.deleted) - Number(b.deleted))
          }
        } catch {
          if (sequence === userSearchSequence) {
            userResults.value = []
          }
        }
      }, 300)
    }

    const debounceApiKeySearch = () => {
      if (apiKeySearchTimeout) clearTimeout(apiKeySearchTimeout)
      apiKeySearchTimeout = setTimeout(async () => {
        try {
          apiKeyResults.value = await adminAPI.usage.searchApiKeys(
            filters.value.user_id,
            apiKeyKeyword.value || '',
            { basePath: `${props.apiBasePath}/search-api-keys` },
          )
        } catch {
          apiKeyResults.value = []
        }
      }, 300)
    }

    const selectUser = async (u: SimpleUser) => {
      clearPendingUserSearch()
      userKeyword.value = u.email
      showUserDropdown.value = false
      filters.value.user_id = u.id
      clearApiKey()

      // Auto-load API keys for this user
      try {
        apiKeyResults.value = await adminAPI.usage.searchApiKeys(u.id, '', {
          basePath: `${props.apiBasePath}/search-api-keys`,
        })
      } catch {
        apiKeyResults.value = []
      }

      emitChange()
    }

    const clearUser = () => {
      clearPendingUserSearch()
      userKeyword.value = ''
      userResults.value = []
      showUserDropdown.value = false
      filters.value.user_id = undefined
      clearApiKey()
      emitChange()
    }

    const selectApiKey = (k: SimpleApiKey) => {
      apiKeyKeyword.value = k.name || String(k.id)
      showApiKeyDropdown.value = false
      filters.value.api_key_id = k.id
      emitChange()
    }

    const clearApiKey = () => {
      apiKeyKeyword.value = ''
      apiKeyResults.value = []
      showApiKeyDropdown.value = false
      filters.value.api_key_id = undefined
    }

    const onClearApiKey = () => {
      clearApiKey()
      emitChange()
    }

    const debounceAccountSearch = () => {
      if (accountSearchTimeout) clearTimeout(accountSearchTimeout)
      accountSearchTimeout = setTimeout(async () => {
        if (!accountKeyword.value) {
          accountResults.value = []
          return
        }
        try {
          const res = await adminAPI.accounts.list(1, 20, { search: accountKeyword.value })
          accountResults.value = res.items.map((a) => ({ id: a.id, name: a.name }))
        } catch {
          accountResults.value = []
        }
      }, 300)
    }

    const selectAccount = (a: SimpleAccount) => {
      accountKeyword.value = a.name
      showAccountDropdown.value = false
      filters.value.account_id = a.id
      emitChange()
    }

    const clearAccount = () => {
      accountKeyword.value = ''
      accountResults.value = []
      showAccountDropdown.value = false
      filters.value.account_id = undefined
      emitChange()
    }

    const onApiKeyFocus = () => {
      showApiKeyDropdown.value = true
      // Trigger search if no results yet
      if (apiKeyResults.value.length === 0) {
        debounceApiKeySearch()
      }
    }

    const onDocumentClick = (e: MouseEvent) => {
      const target = e.target as Node | null
      if (!target) return

      const clickedInsideUser = userSearchRef.value?.contains(target) ?? false
      const clickedInsideApiKey = apiKeySearchRef.value?.contains(target) ?? false
      const clickedInsideAccount = accountSearchRef.value?.contains(target) ?? false

      if (!clickedInsideUser) showUserDropdown.value = false
      if (!clickedInsideApiKey) showApiKeyDropdown.value = false
      if (!clickedInsideAccount) showAccountDropdown.value = false
    }

    watch(
      () => props.startDate,
      (value) => {
        filters.value.start_date = value
      },
      { immediate: true },
    )

    watch(
      () => props.endDate,
      (value) => {
        filters.value.end_date = value
      },
      { immediate: true },
    )

    watch(
      () => filters.value.user_id,
      (userId) => {
        if (!userId) {
          clearPendingUserSearch()
          userKeyword.value = ''
          userResults.value = []
        }
      },
    )

    watch(
      () => filters.value.api_key_id,
      (apiKeyId) => {
        if (!apiKeyId) {
          apiKeyKeyword.value = ''
          apiKeyResults.value = []
        }
      },
    )

    watch(
      () => filters.value.account_id,
      (accountId) => {
        if (!accountId) {
          accountKeyword.value = ''
          accountResults.value = []
        }
      },
    )

    onMounted(async () => {
      document.addEventListener('click', onDocumentClick)
      try {
        const gs = await adminAPI.groups.getAll()
        groupOptions.value.push(
          ...gs.map((g: { id: string; name: string }) => ({ value: g.id, label: g.name })),
        )
      } catch {
        // Ignore filter option loading errors (page still usable)
      }
    })

    onUnmounted(() => {
      clearPendingUserSearch()
      document.removeEventListener('click', onDocumentClick)
    })

    // 供外部(如用户排行下钻)在程序化设置 user_id 后回显选中的用户邮箱
    const setUserKeyword = (email: string) => {
      clearPendingUserSearch()
      userKeyword.value = email
      userResults.value = []
      showUserDropdown.value = false
    }

    const getUserSearchRevision = () => userSearchSequence

    const exposedHandle = ctx.expose({ getUserSearchRevision, setUserKeyword })

    const $ = ui.bindings({
      t,
      debounceUserSearch,
      showUserDropdown,
      userKeyword,
      clearUser,
      filters,
      userResults,
      selectUser,
      debounceApiKeySearch,
      onApiKeyFocus,
      apiKeyKeyword,
      onClearApiKey,
      apiKeyResults,
      selectApiKey,
      showApiKeyDropdown,
      modelOptions,
      emitChange,
      debounceAccountSearch,
      showAccountDropdown,
      accountKeyword,
      clearAccount,
      accountResults,
      selectAccount,
      requestTypeOptions,
      compactionOptions,
      billingTypeOptions,
      billingModeOptions,
      upstreamModelMismatchOptions,
      errorPhaseOptions,
      errorCategoryOptions,
      statusCodeOptions,
      groupOptions,
    })
    return Object.assign(
      () => (
        <div
          {...ui.dom({
            className: ctx.props.flat
              ? 'components-admin-usage-usage-filters__panel-10 filter-toolbar'
              : 'components-admin-usage-usage-filters__panel-11 card-body card filter-toolbar',
          })}
        >
          {
            <div className="components-admin-usage-usage-filters__panel">
              {
                <div className="components-admin-usage-usage-filters__panel-2">
                  {
                    <div
                      {...ui.dom({
                        ref: ctx.attach('userSearchRef', userSearchRef),
                        className: 'components-admin-usage-usage-filters__panel-3 usage-filter-dropdown',
                      })}
                    >
                      {<label className="input-label">{ui.text($.t('admin.usage.userFilter'))}</label>}
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'components-admin-usage-usage-filters__field input',
                              placeholder: $.t('admin.usage.allUsers'),
                              onInput: $.debounceUserSearch,
                              onFocus: () => {
                                $.showUserDropdown = true
                              },
                            },
                            ui.control(
                              'input',
                              'text',
                              $.userKeyword,
                              ($next: any) => {
                                $.userKeyword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.filters.user_id ? (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            onClick: $.clearUser,
                            className: 'components-admin-usage-usage-filters__action',
                            'aria-label': $.t('common.clearFilter', {
                              name: $.t('admin.usage.userFilter'),
                            }),
                          })}
                        >
                          {' ✕ '}
                        </LiquidButton>
                      ) : null}
                      {$.showUserDropdown ? (
                        <div className="components-admin-usage-usage-filters__panel-4 dropdown dropdown--menu">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: $.clearUser,
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span className="components-admin-usage-usage-filters__text-3">
                                  {ui.text($.t('admin.usage.allUsers'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {ui.list($.userResults, (u) => (
                            <LiquidButton
                              key={u.id}
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.selectUser(u)
                                },
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span>
                                  {ui.text(u.email)}
                                  {u.deleted ? (
                                    <span className="components-admin-usage-usage-filters__text">
                                      {'（'}
                                      {ui.text($.t('admin.usage.userDeletedBadge'))}
                                      {'）'}
                                    </span>
                                  ) : null}
                                </span>
                              }
                              {
                                <span className="components-admin-usage-usage-filters__text-2">
                                  {'#'}
                                  {ui.text(u.id)}
                                </span>
                              }
                            </LiquidButton>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        ref: ctx.attach('apiKeySearchRef', apiKeySearchRef),
                        className: 'components-admin-usage-usage-filters__panel-3 usage-filter-dropdown',
                      })}
                    >
                      {<label className="input-label">{ui.text($.t('usage.apiKeyFilter'))}</label>}
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'components-admin-usage-usage-filters__field input',
                              placeholder: $.t('admin.usage.allApiKeys'),
                              onInput: $.debounceApiKeySearch,
                              onFocus: $.onApiKeyFocus,
                            },
                            ui.control(
                              'input',
                              'text',
                              $.apiKeyKeyword,
                              ($next: any) => {
                                $.apiKeyKeyword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.filters.api_key_id ? (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            onClick: $.onClearApiKey,
                            className: 'components-admin-usage-usage-filters__action',
                            'aria-label': $.t('common.clearFilter', {
                              name: $.t('usage.apiKeyFilter'),
                            }),
                          })}
                        >
                          {' ✕ '}
                        </LiquidButton>
                      ) : null}
                      {$.showApiKeyDropdown ? (
                        <div className="components-admin-usage-usage-filters__panel-4 dropdown dropdown--menu">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: $.onClearApiKey,
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span className="components-admin-usage-usage-filters__text-3">
                                  {ui.text($.t('admin.usage.allApiKeys'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {ui.list($.apiKeyResults, (k) => (
                            <LiquidButton
                              key={k.id}
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.selectApiKey(k)
                                },
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span className="components-admin-usage-usage-filters__text-3">
                                  {ui.text(k.name || `#${k.id}`)}
                                </span>
                              }
                              {
                                <span className="components-admin-usage-usage-filters__text-2">
                                  {'#'}
                                  {ui.text(k.id)}
                                </span>
                              }
                            </LiquidButton>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div className="components-admin-usage-usage-filters__panel-5">
                      {<label className="input-label">{ui.text($.t('usage.model'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.modelOptions,
                            placeholder: $.t('admin.usage.allModels'),
                            searchable: true,
                            onChange: $.emitChange,
                            modelValue: $.filters.model,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.model = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        ref: ctx.attach('accountSearchRef', accountSearchRef),
                        className: 'components-admin-usage-usage-filters__panel-6 usage-filter-dropdown',
                      })}
                    >
                      {<label className="input-label">{ui.text($.t('admin.usage.account'))}</label>}
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'components-admin-usage-usage-filters__field input',
                              placeholder: $.t('admin.usage.allAccounts'),
                              onInput: $.debounceAccountSearch,
                              onFocus: () => {
                                $.showAccountDropdown = true
                              },
                            },
                            ui.control(
                              'input',
                              'text',
                              $.accountKeyword,
                              ($next: any) => {
                                $.accountKeyword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.filters.account_id ? (
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            onClick: $.clearAccount,
                            className: 'components-admin-usage-usage-filters__action',
                            'aria-label': $.t('common.clearFilter', {
                              name: $.t('admin.usage.account'),
                            }),
                          })}
                        >
                          {' ✕ '}
                        </LiquidButton>
                      ) : null}
                      {$.showAccountDropdown ? (
                        <div className="components-admin-usage-usage-filters__panel-4 dropdown dropdown--menu">
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: $.clearAccount,
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span className="components-admin-usage-usage-filters__text-3">
                                  {ui.text($.t('admin.usage.allAccounts'))}
                                </span>
                              }
                            </LiquidButton>
                          }
                          {ui.list($.accountResults, (a) => (
                            <LiquidButton
                              key={a.id}
                              {...ui.props({
                                variant: 'ghost',
                                type: 'button',
                                onClick: () => {
                                  $.selectAccount(a)
                                },
                                className: 'components-admin-usage-usage-filters__action-2 dropdown-item',
                              })}
                            >
                              {
                                <span className="components-admin-usage-usage-filters__text-3">
                                  {ui.text(a.name)}
                                </span>
                              }
                              {
                                <span className="components-admin-usage-usage-filters__text-2">
                                  {'#'}
                                  {ui.text(a.id)}
                                </span>
                              }
                            </LiquidButton>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  }
                  {ctx.props.mode !== 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-7">
                      {<label className="input-label">{ui.text($.t('usage.type'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.requestTypeOptions,
                            placeholder: $.t('admin.usage.allTypes'),
                            onChange: $.emitChange,
                            modelValue: $.filters.request_type,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.request_type = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode !== 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-7">
                      {<label className="input-label">{ui.text($.t('usage.compactionFilter'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.compactionOptions,
                            onChange: $.emitChange,
                            modelValue: $.filters.native_compaction_v2,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.native_compaction_v2 = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode !== 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-8">
                      {<label className="input-label">{ui.text($.t('admin.usage.billingType'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.billingTypeOptions,
                            placeholder: $.t('admin.usage.allBillingTypes'),
                            onChange: $.emitChange,
                            modelValue: $.filters.billing_type,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.billing_type = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode !== 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-8">
                      {<label className="input-label">{ui.text($.t('admin.usage.billingMode'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.billingModeOptions,
                            placeholder: $.t('admin.usage.allBillingModes'),
                            onChange: $.emitChange,
                            modelValue: $.filters.billing_mode,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.billing_mode = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode === 'usage' ? (
                    <div className="components-admin-usage-usage-filters__panel-5">
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.usage.upstreamModelAudit'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            options: $.upstreamModelMismatchOptions,
                            placeholder: $.t('admin.usage.allUpstreamModelAudit'),
                            onChange: $.emitChange,
                            modelValue: $.filters.upstream_model_mismatch,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.upstream_model_mismatch = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode === 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-7">
                      {<label className="input-label">{ui.text($.t('admin.ops.errorLog.type'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.errorPhaseOptions,
                            placeholder: $.t('admin.usage.allTypes'),
                            onChange: $.emitChange,
                            modelValue: $.filters.error_phase,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.error_phase = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode === 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-7">
                      {<label className="input-label">{ui.text($.t('usage.errors.category'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.errorCategoryOptions,
                            placeholder: $.t('usage.errors.allCategories'),
                            onChange: $.emitChange,
                            modelValue: $.filters.error_category,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.error_category = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {ctx.props.mode === 'errors' ? (
                    <div className="components-admin-usage-usage-filters__panel-7">
                      {<label className="input-label">{ui.text($.t('admin.ops.errorLog.status'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.statusCodeOptions,
                            placeholder: $.t('usage.errors.allStatuses'),
                            onChange: $.emitChange,
                            modelValue: $.filters.status_code,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.status_code = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {
                    <div className="components-admin-usage-usage-filters__panel-8">
                      {<label className="input-label">{ui.text($.t('admin.usage.group'))}</label>}
                      {
                        <Select
                          {...ui.props({
                            options: $.groupOptions,
                            placeholder: $.t('admin.usage.allGroups'),
                            searchable: true,
                            onChange: $.emitChange,
                            modelValue: $.filters.group_id,
                            onUpdateModelValue: ($next: any) => {
                              $.filters.group_id = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {ctx.props.showActions ? (
                <div className="components-admin-usage-usage-filters__panel-9">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: () => {
                          ctx.emit('refresh')
                        },
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.refresh'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        onClick: () => {
                          ctx.emit('reset')
                        },
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.reset'))}
                    </LiquidButton>
                  }
                  {ctx.slot('after-reset', {})}
                  {ctx.props.mode === 'usage' ? (
                    <>
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'destructive',
                            type: 'button',
                            onClick: () => {
                              ctx.emit('cleanup')
                            },
                            className: 'btn btn-danger',
                          })}
                        >
                          {ui.text($.t('admin.usage.cleanup.button'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            type: 'button',
                            onClick: () => {
                              ctx.emit('export')
                            },
                            disabled: ctx.props.exporting,
                            className: 'btn btn-primary',
                          })}
                        >
                          {ui.text($.t('usage.exportExcel'))}
                        </LiquidButton>
                      }
                    </>
                  ) : null}
                </div>
              ) : null}
            </div>
          }
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
