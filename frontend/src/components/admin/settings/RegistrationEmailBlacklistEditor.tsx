import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api'
import type { BlacklistedEmailUser } from '@/api/admin/users'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores'
import { extractApiErrorMessage } from '@/utils/apiError'
import { mergeIntoBlacklist, parseBlacklistInput } from '@/utils/registrationEmailBlacklist'

import * as ui from '@/ui/view'

export default ui.view('RegistrationEmailBlacklistEditor', [], [], [], (_ctx) => {
  const VISIBLE_LIMIT = 200
  const INVALID_SAMPLE_LIMIT = 10
  const DISABLE_BATCH_SIZE = 1000

  const { t, locale } = useI18n()
  const appStore = useAppStore()

  const loading = ref(true)
  const loadError = ref(false)
  const savedEmails = ref<string[]>([])
  const maxEntries = ref(20000)

  const editorOpen = ref(false)
  const draft = ref<string[]>([])
  const bulkInput = ref('')
  const search = ref('')
  const saving = ref(false)
  const discardConfirmOpen = ref(false)
  const addResult = ref<{ added: number; duplicates: number; invalid: string[] } | null>(null)

  const checking = ref(false)
  const disableDialogOpen = ref(false)
  const disabling = ref(false)
  const matchedUsers = ref<BlacklistedEmailUser[]>([])

  const savedSet = computed(() => new Set(savedEmails.value))
  const draftSet = computed(() => new Set(draft.value))
  const pendingAdded = computed(() => draft.value.filter((email) => !savedSet.value.has(email)).length)
  const pendingRemoved = computed(
    () => savedEmails.value.filter((email) => !draftSet.value.has(email)).length,
  )
  const dirty = computed(() => pendingAdded.value > 0 || pendingRemoved.value > 0)

  const filtered = computed(() => {
    const keyword = search.value.trim().toLowerCase()
    if (!keyword) {
      return draft.value
    }
    return draft.value.filter((email) => email.includes(keyword))
  })
  const visible = computed(() => filtered.value.slice(0, VISIBLE_LIMIT))
  const invalidSample = computed(() => {
    const invalid = addResult.value?.invalid ?? []
    const sample = invalid.slice(0, INVALID_SAMPLE_LIMIT).join(', ')
    return invalid.length > INVALID_SAMPLE_LIMIT ? `${sample} …` : sample
  })

  function formatCount(value: number): string {
    return value.toLocaleString(locale.value)
  }

  async function load() {
    loading.value = true
    loadError.value = false
    try {
      const result = await adminAPI.settings.getRegistrationEmailBlacklist()
      savedEmails.value = result.emails ?? []
      if (result.max > 0) {
        maxEntries.value = result.max
      }
    } catch (error) {
      loadError.value = true
      console.error('Failed to load registration email blacklist:', error)
    } finally {
      loading.value = false
    }
  }

  function openEditor() {
    draft.value = [...savedEmails.value]
    bulkInput.value = ''
    search.value = ''
    addResult.value = null
    editorOpen.value = true
  }

  function closeEditor() {
    if (saving.value) {
      return
    }
    if (dirty.value) {
      discardConfirmOpen.value = true
      return
    }
    editorOpen.value = false
  }

  function discardDraft() {
    discardConfirmOpen.value = false
    editorOpen.value = false
  }

  function addBulk() {
    const parsed = parseBlacklistInput(bulkInput.value)
    const merged = mergeIntoBlacklist(draft.value, parsed.valid)
    draft.value = merged.list
    addResult.value = {
      added: merged.added.length,
      duplicates: parsed.duplicates + merged.duplicates,
      invalid: parsed.invalid,
    }
    bulkInput.value = parsed.invalid.join('\n')
    search.value = ''
  }

  function removeEmail(email: string) {
    draft.value = draft.value.filter((item) => item !== email)
  }

  function clearDraft() {
    draft.value = []
    search.value = ''
  }

  async function save() {
    saving.value = true
    let added: string[] = []
    try {
      const result = await adminAPI.settings.updateRegistrationEmailBlacklist(draft.value)
      savedEmails.value = result.emails ?? []
      added = result.added ?? []
      appStore.showSuccess(
        t('admin.settings.registration.emailBlacklist.saved', {
          count: formatCount(savedEmails.value.length),
        }),
      )
      editorOpen.value = false
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
      return
    } finally {
      saving.value = false
    }
    if (added.length > 0) {
      await checkRegisteredUsers(added, { silentWhenNone: true })
    }
  }

  async function checkRegisteredUsers(emails: string[], options: { silentWhenNone?: boolean } = {}) {
    if (emails.length === 0) {
      return
    }
    checking.value = true
    try {
      const result = await adminAPI.users.findBlacklistedEmailUsers(emails)
      matchedUsers.value = result.items ?? []
      if (matchedUsers.value.length > 0) {
        disableDialogOpen.value = true
      } else if (!options.silentWhenNone) {
        appStore.showInfo(t('admin.settings.registration.emailBlacklist.noActiveMatches'))
      }
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      checking.value = false
    }
  }

  function closeDisableDialog() {
    if (disabling.value) {
      return
    }
    disableDialogOpen.value = false
  }

  // 分批提交；失败时弹窗只保留尚未提交的用户，重试从断点继续（已禁用的用户后端会跳过）。
  async function disableMatchedUsers() {
    disabling.value = true
    let affected = 0
    try {
      while (matchedUsers.value.length > 0) {
        const batch = matchedUsers.value.slice(0, DISABLE_BATCH_SIZE)
        const result = await adminAPI.users.batchDisable(batch.map((user) => user.id))
        affected += result.affected
        matchedUsers.value = matchedUsers.value.slice(batch.length)
      }
      appStore.showSuccess(
        t('admin.settings.registration.emailBlacklist.disabled', { count: formatCount(affected) }),
      )
      disableDialogOpen.value = false
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      disabling.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({
    t,
    loading,
    load,
    loadError,
    formatCount,
    savedEmails,
    checking,
    checkRegisteredUsers,
    openEditor,
    editorOpen,
    closeEditor,
    saving,
    dirty,
    draft,
    maxEntries,
    save,
    bulkInput,
    addBulk,
    addResult,
    invalidSample,
    pendingAdded,
    pendingRemoved,
    search,
    clearDraft,
    filtered,
    visible,
    savedSet,
    removeEmail,
    VISIBLE_LIMIT,
    discardConfirmOpen,
    discardDraft,
    disableDialogOpen,
    closeDisableDialog,
    disabling,
    disableMatchedUsers,
    matchedUsers,
  })
  return () => (
    <div className="border-t border-gray-100 pt-4 dark:border-dark-700" data-testid="email-blacklist-editor">
      {
        <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
          {
            <div className="min-w-0">
              {
                <label className="font-medium text-gray-900 dark:text-white">
                  {ui.text($.t('admin.settings.registration.emailBlacklist.title'))}
                </label>
              }
              {
                <p className="mt-1 text-sm text-gray-500 dark:text-gray-400">
                  {ui.text($.t('admin.settings.registration.emailBlacklist.hint'))}
                </p>
              }
              {
                <p className="mt-2 text-sm" data-testid="email-blacklist-summary">
                  {$.loading ? (
                    <span className="text-gray-500 dark:text-gray-400">{ui.text($.t('common.loading'))}</span>
                  ) : $.loadError ? (
                    <span className="text-red-600 dark:text-red-400">
                      {ui.text($.t('admin.settings.registration.emailBlacklist.loadFailed'))}{' '}
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: 'ml-2 underline',
                            onClick: $.load,
                          })}
                        >
                          {ui.text($.t('admin.settings.registration.emailBlacklist.retry'))}
                        </LiquidButton>
                      }
                    </span>
                  ) : (
                    <span className="text-gray-700 dark:text-gray-300">
                      {ui.text(
                        $.t('admin.settings.registration.emailBlacklist.count', {
                          count: $.formatCount($.savedEmails.length),
                        }),
                      )}
                    </span>
                  )}
                </p>
              }
            </div>
          }
          {
            <div className="flex shrink-0 gap-2">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: 'btn btn-secondary btn-sm',
                    disabled: $.loading || $.loadError || $.savedEmails.length === 0 || $.checking,
                    'data-testid': 'email-blacklist-check',
                    onClick: () => {
                      $.checkRegisteredUsers($.savedEmails)
                    },
                  })}
                >
                  {<Icon {...ui.props({ name: 'search', size: 'sm', className: 'mr-1' })} />}{' '}
                  {ui.text($.t('admin.settings.registration.emailBlacklist.checkUsers'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    size: 'sm',
                    type: 'button',
                    className: 'btn btn-primary btn-sm',
                    disabled: $.loading || $.loadError || $.checking,
                    'data-testid': 'email-blacklist-edit',
                    onClick: $.openEditor,
                  })}
                >
                  {ui.text($.t('admin.settings.registration.emailBlacklist.edit'))}
                </LiquidButton>
              }
            </div>
          }
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.editorOpen,
            title: $.t('admin.settings.registration.emailBlacklist.editorTitle'),
            width: 'wide',
            closeOnEscape: false,
            onClose: $.closeEditor,
            slots: {
              footer: () => (
                <div className="flex justify-end gap-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.saving,
                        onClick: $.closeEditor,
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        type: 'button',
                        className: 'btn btn-primary',
                        disabled: $.saving || !$.dirty || $.draft.length > $.maxEntries,
                        'data-testid': 'email-blacklist-save',
                        onClick: $.save,
                      })}
                    >
                      {ui.text(
                        $.saving
                          ? $.t('common.saving')
                          : $.t('admin.settings.registration.emailBlacklist.save'),
                      )}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <div className="space-y-5">
              {
                <section>
                  {
                    <label
                      className="text-sm font-medium text-gray-700 dark:text-gray-300"
                      htmlFor="email-blacklist-bulk"
                    >
                      {ui.text($.t('admin.settings.registration.emailBlacklist.bulkLabel'))}
                    </label>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        {
                          id: 'email-blacklist-bulk',
                          rows: '5',
                          className: 'input mt-2 w-full font-mono text-sm',
                          placeholder: $.t('admin.settings.registration.emailBlacklist.bulkPlaceholder'),
                          'data-testid': 'email-blacklist-bulk-input',
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.bulkInput,
                          ($next: any) => {
                            $.bulkInput = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <div className="mt-2 flex flex-wrap items-center gap-3">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: 'btn btn-secondary btn-sm',
                            disabled: !$.bulkInput.trim(),
                            'data-testid': 'email-blacklist-bulk-add',
                            onClick: $.addBulk,
                          })}
                        >
                          {<Icon {...ui.props({ name: 'plus', size: 'sm', className: 'mr-1' })} />}{' '}
                          {ui.text($.t('admin.settings.registration.emailBlacklist.bulkAdd'))}
                        </LiquidButton>
                      }
                      {$.addResult ? (
                        <span
                          className="text-sm text-gray-600 dark:text-gray-400"
                          data-testid="email-blacklist-add-result"
                        >
                          {ui.text(
                            $.t('admin.settings.registration.emailBlacklist.addResult', {
                              added: $.formatCount($.addResult.added),
                              duplicates: $.formatCount($.addResult.duplicates),
                            }),
                          )}
                        </span>
                      ) : null}
                    </div>
                  }
                  {$.addResult && $.addResult.invalid.length > 0 ? (
                    <p
                      className="mt-2 break-all text-sm text-amber-600 dark:text-amber-400"
                      data-testid="email-blacklist-invalid"
                    >
                      {ui.text(
                        $.t('admin.settings.registration.emailBlacklist.invalidResult', {
                          count: $.formatCount($.addResult.invalid.length),
                          sample: $.invalidSample,
                        }),
                      )}
                    </p>
                  ) : null}
                </section>
              }
              {
                <section>
                  {
                    <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                      {
                        <div className="text-sm font-medium text-gray-700 dark:text-gray-300">
                          {ui.text(
                            $.t('admin.settings.registration.emailBlacklist.listLabel', {
                              count: $.formatCount($.draft.length),
                            }),
                          )}{' '}
                          {$.pendingAdded > 0 || $.pendingRemoved > 0 ? (
                            <span
                              className="ml-2 font-normal text-primary-600 dark:text-primary-400"
                              data-testid="email-blacklist-pending"
                            >
                              {ui.text(
                                $.t('admin.settings.registration.emailBlacklist.pending', {
                                  added: $.formatCount($.pendingAdded),
                                  removed: $.formatCount($.pendingRemoved),
                                }),
                              )}
                            </span>
                          ) : null}
                        </div>
                      }
                      {
                        <div className="flex items-center gap-2">
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'search',
                                  className: 'input w-full text-sm sm:w-64',
                                  placeholder: $.t(
                                    'admin.settings.registration.emailBlacklist.searchPlaceholder',
                                  ),
                                  'data-testid': 'email-blacklist-search',
                                },
                                ui.control(
                                  'input',
                                  'search',
                                  $.search,
                                  ($next: any) => {
                                    $.search = $next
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
                                size: 'sm',
                                type: 'button',
                                className: 'btn btn-secondary btn-sm shrink-0',
                                disabled: $.draft.length === 0,
                                'data-testid': 'email-blacklist-clear',
                                onClick: $.clearDraft,
                              })}
                            >
                              {ui.text($.t('admin.settings.registration.emailBlacklist.clear'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="mt-2 max-h-80 overflow-y-auto rounded-lg border border-gray-200 dark:border-dark-600">
                      {$.draft.length === 0 ? (
                        <p className="p-4 text-sm text-gray-500 dark:text-gray-400">
                          {ui.text($.t('admin.settings.registration.emailBlacklist.empty'))}
                        </p>
                      ) : $.filtered.length === 0 ? (
                        <p className="p-4 text-sm text-gray-500 dark:text-gray-400">
                          {ui.text($.t('admin.settings.registration.emailBlacklist.noMatch'))}
                        </p>
                      ) : (
                        <ul className="divide-y divide-gray-100 dark:divide-dark-700">
                          {ui.list($.visible, (email) => (
                            <li
                              key={email}
                              className="flex items-center justify-between gap-3 px-3 py-1.5"
                              data-testid="email-blacklist-row"
                            >
                              {
                                <span
                                  {...ui.dom({
                                    className:
                                      'min-w-0 truncate font-mono text-sm text-gray-800 dark:text-gray-200',
                                    title: email,
                                  })}
                                >
                                  {ui.text(email)}{' '}
                                  {!$.savedSet.has(email) ? (
                                    <span className="ml-2 rounded bg-primary-50 px-1.5 py-0.5 font-sans text-xs text-primary-700 dark:bg-primary-900/30 dark:text-primary-300">
                                      {ui.text($.t('admin.settings.registration.emailBlacklist.newTag'))}
                                    </span>
                                  ) : null}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className:
                                      'shrink-0 rounded p-1 text-gray-400 hover:bg-red-50 hover:text-red-600 dark:hover:bg-dark-700 dark:hover:text-red-400',
                                    title: $.t('admin.settings.registration.emailBlacklist.remove'),
                                    'aria-label': $.t('admin.settings.registration.emailBlacklist.remove'),
                                    onClick: () => {
                                      $.removeEmail(email)
                                    },
                                  })}
                                >
                                  {<Icon {...ui.props({ name: 'x', size: 'sm' })} />}
                                </LiquidButton>
                              }
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                  }
                  {$.filtered.length > $.VISIBLE_LIMIT ? (
                    <p className="mt-2 text-xs text-gray-500 dark:text-gray-400">
                      {ui.text(
                        $.t('admin.settings.registration.emailBlacklist.truncated', {
                          limit: $.VISIBLE_LIMIT,
                          total: $.formatCount($.filtered.length),
                        }),
                      )}
                    </p>
                  ) : null}
                  {$.draft.length > $.maxEntries ? (
                    <p
                      className="mt-2 text-sm text-red-600 dark:text-red-400"
                      data-testid="email-blacklist-too-many"
                    >
                      {ui.text(
                        $.t('admin.settings.registration.emailBlacklist.tooMany', {
                          max: $.formatCount($.maxEntries),
                        }),
                      )}
                    </p>
                  ) : null}
                </section>
              }
            </div>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.discardConfirmOpen,
            title: $.t('admin.settings.registration.emailBlacklist.discardTitle'),
            message: $.t('admin.settings.registration.emailBlacklist.discardMessage', {
              added: $.formatCount($.pendingAdded),
              removed: $.formatCount($.pendingRemoved),
            }),
            confirmText: $.t('admin.settings.registration.emailBlacklist.discardConfirm'),
            cancelText: $.t('admin.settings.registration.emailBlacklist.discardCancel'),
            danger: true,
            onConfirm: $.discardDraft,
            onCancel: () => {
              $.discardConfirmOpen = false
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.disableDialogOpen,
            title: $.t('admin.settings.registration.emailBlacklist.disableTitle'),
            width: 'normal',
            zIndex: 60,
            onClose: $.closeDisableDialog,
            slots: {
              footer: () => (
                <div className="flex justify-end gap-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        disabled: $.disabling,
                        onClick: $.closeDisableDialog,
                      })}
                    >
                      {ui.text($.t('admin.settings.registration.emailBlacklist.disableLater'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'destructive',
                        type: 'button',
                        className: 'btn btn-danger',
                        disabled: $.disabling,
                        'data-testid': 'email-blacklist-disable-confirm',
                        onClick: $.disableMatchedUsers,
                      })}
                    >
                      {ui.text(
                        $.t('admin.settings.registration.emailBlacklist.disableConfirm', {
                          count: $.formatCount($.matchedUsers.length),
                        }),
                      )}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <div className="space-y-3">
              {
                <p className="text-sm text-gray-600 dark:text-gray-400">
                  {ui.text(
                    $.t('admin.settings.registration.emailBlacklist.disableMessage', {
                      count: $.formatCount($.matchedUsers.length),
                    }),
                  )}
                </p>
              }
              {
                <ul
                  className="max-h-72 divide-y divide-gray-100 overflow-y-auto rounded-lg border border-gray-200 dark:divide-dark-700 dark:border-dark-600"
                  data-testid="email-blacklist-matched-users"
                >
                  {ui.list($.matchedUsers, (user) => (
                    <li key={user.id} className="flex items-center justify-between gap-3 px-3 py-1.5 text-sm">
                      {
                        <span
                          {...ui.dom({
                            className: 'min-w-0 truncate font-mono text-gray-800 dark:text-gray-200',
                            title: user.email,
                          })}
                        >
                          {ui.text(user.email)}
                        </span>
                      }
                      {
                        <span className="shrink-0 text-xs text-gray-500 dark:text-gray-400">
                          {user.username ? (
                            <>
                              {ui.text(user.username)}
                              {' · '}
                            </>
                          ) : null}
                          {'#'}
                          {ui.text(user.id)}
                        </span>
                      }
                    </li>
                  ))}
                </ul>
              }
            </div>
          }
        </BaseDialog>
      }
    </div>
  )
})
