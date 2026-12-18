import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useKeyedDebouncedSearch } from '@/composables/useKeyedDebouncedSearch'
import { adminAPI } from '@/api/admin'
import type { CodexModelsManifestConfig } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'CodexManifestAccountsField',
  ['groupId', 'modelValue', 'accountNames'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    interface SimpleAccount {
      id: string
      name: string
    }

    const props = ctx.inputs<{
      groupId: string
      modelValue: CodexModelsManifestConfig
      /** 已选账号 ID → 名称映射；无法解析的 ID 以 #<id> 展示 */
      accountNames?: Record<string, string>
    }>()

    const emit = ctx.events<{
      (event: 'update:modelValue', value: CodexModelsManifestConfig): void
    }>()

    const { t } = useI18n()

    // 本次会话内新选账号的名称缓存：props.accountNames 只覆盖打开对话框时已存的
    // ID，搜索新选的账号名称由组件自己记住，避免标签闪现 #<id>。
    const localNames = ref<Record<string, string>>({})

    const config = computed(() => props.modelValue)

    const emitUpdate = (patch: Partial<CodexModelsManifestConfig>) => {
      emit('update:modelValue', { ...props.modelValue, ...patch })
    }

    const accountLabel = (id: string) => props.accountNames?.[id] ?? localNames.value[id] ?? `#${id}`

    const searchKeyword = ref('')
    const searchResults = ref<SimpleAccount[]>([])
    const showDropdown = ref(false)
    const showValidationError = ref(false)
    const searchContainerRef = ref<HTMLElement | null>(null)

    // 点击下拉容器外部时收起（与 GroupsView 模型路由下拉同一模式）。
    const handleDocumentClick = (event: MouseEvent) => {
      const target = event.target as HTMLElement
      if (searchContainerRef.value && !searchContainerRef.value.contains(target)) {
        showDropdown.value = false
      }
    }
    onMounted(() => {
      document.addEventListener('click', handleDocumentClick)
    })
    onUnmounted(() => {
      document.removeEventListener('click', handleDocumentClick)
    })

    const searchRunner = useKeyedDebouncedSearch<SimpleAccount[]>({
      delay: 300,
      search: async (keyword, { signal }) => {
        const res = await adminAPI.accounts.list(
          1,
          20,
          {
            search: keyword,
            platform: 'openai',
            group: String(props.groupId),
          },
          { signal },
        )
        return res.items.map((account) => ({
          id: account.id,
          name: account.name,
        }))
      },
      onSuccess: (_key, result) => {
        searchResults.value = result
      },
      onError: () => {
        searchResults.value = []
      },
    })

    const searchAccounts = () => {
      searchRunner.trigger('codex-manifest', searchKeyword.value)
    }

    const onSearchFocus = () => {
      showDropdown.value = true
      if (searchResults.value.length === 0) {
        searchAccounts()
      }
    }

    const selectAccount = (account: SimpleAccount) => {
      if (props.modelValue.account_ids.includes(account.id)) return
      localNames.value[account.id] = account.name
      emitUpdate({
        account_ids: [...props.modelValue.account_ids, account.id],
      })
      searchKeyword.value = ''
      showDropdown.value = false
      showValidationError.value = false
    }

    const removeAccount = (id: string) => {
      emitUpdate({
        account_ids: props.modelValue.account_ids.filter((accountId) => accountId !== id),
      })
    }

    /** 校验：开启后至少一个账号。返回是否通过；不通过时展示错误提示。 */
    const validate = (): boolean => {
      if (props.modelValue.enabled && props.modelValue.account_ids.length === 0) {
        showValidationError.value = true
        return false
      }
      showValidationError.value = false
      return true
    }

    const resetValidation = () => {
      showValidationError.value = false
    }

    const exposedHandle = ctx.expose({ validate, resetValidation })

    const $ = ui.bindings({
      t,
      config,
      emitUpdate,
      accountLabel,
      removeAccount,
      searchAccounts,
      onSearchFocus,
      searchKeyword,
      searchResults,
      selectAccount,
      showDropdown,
      showValidationError,
    })
    return Object.assign(
      () => (
        <div className="border-t border-gray-200 pt-4 mt-4 dark:border-dark-400">
          {
            <div className="mb-3 flex items-start justify-between gap-3">
              {
                <div className="min-w-0 flex-1">
                  {
                    <label className="text-sm font-medium text-gray-700 dark:text-gray-300">
                      {ui.text($.t('admin.groups.codexModelsManifest.title'))}
                    </label>
                  }
                  {
                    <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                      {ui.text($.t('admin.groups.codexModelsManifest.hint'))}
                    </p>
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    'data-testid': 'codex-manifest-toggle',
                    className: [
                      'relative inline-flex h-6 w-11 flex-shrink-0 items-center rounded-full transition-colors',
                      $.config.enabled ? 'bg-primary-500' : 'bg-gray-300 dark:bg-dark-600',
                    ],
                    'aria-label': $.t('admin.groups.codexModelsManifest.enable'),
                    onClick: () => {
                      $.emitUpdate({
                        enabled: !$.config.enabled,
                      })
                    },
                  })}
                >
                  {
                    <span
                      {...ui.dom({
                        className: [
                          'inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform',
                          $.config.enabled ? 'translate-x-6' : 'translate-x-1',
                        ],
                      })}
                    />
                  }
                </LiquidButton>
              }
            </div>
          }
          {$.config.enabled ? (
            <div>
              {
                <p className="mb-2 text-xs text-gray-500 dark:text-gray-400">
                  {ui.text($.t('admin.groups.codexModelsManifest.enabledHint'))}
                </p>
              }
              {
                <label className="input-label">
                  {ui.text($.t('admin.groups.codexModelsManifest.accounts'))}
                </label>
              }
              {$.config.account_ids.length > 0 ? (
                <div className="mb-2 flex flex-wrap gap-1.5" data-testid="codex-manifest-selected-tags">
                  {ui.list($.config.account_ids, (id) => (
                    <span
                      key={id}
                      className="inline-flex items-center gap-1 rounded-full bg-primary-100 px-2.5 py-1 text-xs font-medium text-primary-700 dark:bg-primary-900/30 dark:text-primary-300"
                    >
                      {ui.text($.accountLabel(id))}{' '}
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className:
                              'ml-0.5 text-primary-500 hover:text-primary-700 dark:hover:text-primary-200',
                            'aria-label': `remove account ${id}`,
                            onClick: () => {
                              $.removeAccount(id)
                            },
                          })}
                        >
                          {<Icon {...ui.props({ name: 'x', size: 'xs' })} />}
                        </LiquidButton>
                      }
                    </span>
                  ))}
                </div>
              ) : null}
              {
                <div
                  {...ui.dom({
                    className: 'relative',
                    ref: ctx.attach('searchContainerRef', searchContainerRef),
                  })}
                >
                  {
                    <input
                      {...ui.dom(
                        {
                          type: 'text',
                          className: 'input text-sm',
                          'data-testid': 'codex-manifest-search',
                          placeholder: $.t('admin.groups.codexModelsManifest.searchPlaceholder'),
                          onInput: $.searchAccounts,
                          onFocus: $.onSearchFocus,
                        },
                        ui.control(
                          'input',
                          'text',
                          $.searchKeyword,
                          ($next: any) => {
                            $.searchKeyword = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {$.showDropdown && ($.searchResults.length > 0 || $.searchKeyword.trim() !== '') ? (
                    <div
                      className="absolute z-50 mt-1 max-h-48 w-full overflow-auto rounded-lg border bg-white shadow-lg dark:border-dark-600 dark:bg-dark-800"
                      data-testid="codex-manifest-dropdown"
                    >
                      {$.searchResults.length === 0 ? (
                        <p
                          className="px-3 py-2 text-sm text-gray-400"
                          data-testid="codex-manifest-search-empty"
                        >
                          {ui.text($.t('admin.groups.codexModelsManifest.searchEmpty'))}
                        </p>
                      ) : null}
                      {ui.list($.searchResults, (account) => (
                        <LiquidButton
                          key={account.id}
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'w-full px-3 py-2 text-left text-sm hover:bg-gray-100 dark:hover:bg-dark-700',
                              {
                                'opacity-50': $.config.account_ids.includes(account.id),
                              },
                            ],
                            disabled: $.config.account_ids.includes(account.id),
                            onClick: () => {
                              $.selectAccount(account)
                            },
                          })}
                        >
                          {<span>{ui.text(account.name)}</span>}
                          {
                            <span className="ml-2 text-xs text-gray-400">
                              {'#'}
                              {ui.text(account.id)}
                            </span>
                          }
                        </LiquidButton>
                      ))}
                    </div>
                  ) : null}
                </div>
              }
              {
                <div className="mt-3 flex items-start justify-between gap-3">
                  {
                    <div className="min-w-0 flex-1">
                      {
                        <label className="text-sm text-gray-700 dark:text-gray-300">
                          {ui.text($.t('admin.groups.codexModelsManifest.fallback'))}
                        </label>
                      }
                      {
                        <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
                          {ui.text($.t('admin.groups.codexModelsManifest.fallbackHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        type: 'button',
                        'data-testid': 'codex-manifest-fallback-toggle',
                        className: [
                          'relative inline-flex h-6 w-11 flex-shrink-0 items-center rounded-full transition-colors',
                          $.config.fallback_to_scheduler ? 'bg-primary-500' : 'bg-gray-300 dark:bg-dark-600',
                        ],
                        'aria-label': $.t('admin.groups.codexModelsManifest.fallback'),
                        onClick: () => {
                          $.emitUpdate({
                            fallback_to_scheduler: !$.config.fallback_to_scheduler,
                          })
                        },
                      })}
                    >
                      {
                        <span
                          {...ui.dom({
                            className: [
                              'inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform',
                              $.config.fallback_to_scheduler ? 'translate-x-6' : 'translate-x-1',
                            ],
                          })}
                        />
                      }
                    </LiquidButton>
                  }
                </div>
              }
              {$.showValidationError ? (
                <p
                  className="mt-2 text-xs text-red-600 dark:text-red-400"
                  role="alert"
                  data-testid="codex-manifest-validation-error"
                >
                  {ui.text($.t('admin.groups.codexModelsManifest.selectAtLeastOne'))}
                </p>
              ) : null}
            </div>
          ) : (
            <p className="text-xs text-gray-500 dark:text-gray-400">
              {ui.text($.t('admin.groups.codexModelsManifest.disabledHint'))}
            </p>
          )}
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)
