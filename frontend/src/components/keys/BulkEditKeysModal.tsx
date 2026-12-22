import { LiquidButton, LiquidInput, LiquidTextarea, LiquidCheckboxField } from '@/components/liquid'
import DateTimePicker from '@/components/common/DateTimePicker'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { keysAPI } from '@/api'
import { useAppStore } from '@/stores/app'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import type { ApiKey, Group, UpdateApiKeyRequest } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'BulkEditKeysModal',
  ['show', 'selectedKeys', 'groups'],
  ['onClose', 'onUpdated'],
  ['show'],
  (ctx) => {
    type SelectedKey = Pick<ApiKey, 'id' | 'name'>
    type LimitField = 'quota' | 'rate_limit_5h' | 'rate_limit_1d' | 'rate_limit_7d'
    type IPField = 'ip_whitelist' | 'ip_blacklist'
    type EditableField = LimitField | IPField | 'group_id' | 'status' | 'expires_at'

    const props = ctx.inputs<{
      show: boolean
      selectedKeys: SelectedKey[]
      groups: Group[]
    }>()

    const emit = ctx.events<{
      close: []
      updated: [succeededIds: string[]]
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const submitting = ref(false)
    const pendingKeys = ref<SelectedKey[]>([])
    const failures = ref<Array<{ id: string; name: string; message: string }>>([])
    const enabled = reactive<Record<EditableField, boolean>>({
      group_id: false,
      status: false,
      quota: false,
      rate_limit_5h: false,
      rate_limit_1d: false,
      rate_limit_7d: false,
      expires_at: false,
      ip_whitelist: false,
      ip_blacklist: false,
    })
    const groupId = ref<string | null>(null)
    const status = ref<'active' | 'inactive'>('active')
    const limits = reactive<Record<LimitField, string | number>>({
      quota: '',
      rate_limit_5h: '',
      rate_limit_1d: '',
      rate_limit_7d: '',
    })
    const ipLists = reactive<Record<IPField, string>>({ ip_whitelist: '', ip_blacklist: '' })
    const neverExpires = ref(false)
    const expirationDate = ref('')
    const limitFields: Array<{ key: LimitField; label: string }> = [
      { key: 'quota', label: 'keys.quotaAmount' },
      { key: 'rate_limit_5h', label: 'keys.rateLimit5h' },
      { key: 'rate_limit_1d', label: 'keys.rateLimit1d' },
      { key: 'rate_limit_7d', label: 'keys.rateLimit7d' },
    ]
    const ipFields: Array<{ key: IPField; label: string }> = [
      { key: 'ip_whitelist', label: 'keys.ipWhitelist' },
      { key: 'ip_blacklist', label: 'keys.ipBlacklist' },
    ]

    const groupOptions = computed(() =>
      props.groups.map((group) => ({
        value: group.id,
        label: group.name,
      })),
    )
    const statusOptions = computed(() => [
      { value: 'active', label: t('keys.enable') },
      { value: 'inactive', label: t('keys.disable') },
    ])

    const validationError = computed(() => {
      if (enabled.group_id && !props.groups.some((group) => group.id === groupId.value)) {
        return t('keys.groupRequired')
      }
      for (const { key } of limitFields) {
        if (!enabled[key]) continue
        const value = String(limits[key]).trim()
        if (!value || !Number.isFinite(Number(value)) || Number(value) < 0) {
          return t('keys.bulkEdit.invalidLimit')
        }
      }
      if (enabled.expires_at && !neverExpires.value && !Number.isFinite(Date.parse(expirationDate.value))) {
        return t('keys.bulkEdit.invalidExpiration')
      }
      return ''
    })

    const canSubmit = computed(
      () =>
        pendingKeys.value.length > 0 &&
        Object.values(enabled).some(Boolean) &&
        !validationError.value &&
        !submitting.value,
    )

    watch(
      () => props.show,
      (show) => {
        if (!show) return
        pendingKeys.value = props.selectedKeys.map(({ id, name }) => ({ id, name }))
        failures.value = []
        for (const field of Object.keys(enabled) as EditableField[]) enabled[field] = false
        for (const { key } of limitFields) limits[key] = ''
        for (const { key } of ipFields) ipLists[key] = ''
        groupId.value = null
        status.value = 'active'
        neverExpires.value = false
        expirationDate.value = ''
      },
      { immediate: true },
    )

    const close = () => {
      if (!submitting.value) emit('close')
    }

    const errorMessage = (error: unknown): string => {
      const candidate = error as {
        message?: unknown
        response?: { data?: { detail?: unknown; message?: unknown } }
      } | null
      const detail =
        candidate?.response?.data?.detail ?? candidate?.response?.data?.message ?? candidate?.message
      return typeof detail === 'string' && detail ? detail : t('keys.failedToSave')
    }

    const submit = async () => {
      if (!canSubmit.value) return

      const updates: UpdateApiKeyRequest = {}
      if (enabled.group_id) updates.group_id = groupId.value
      if (enabled.status) updates.status = status.value
      for (const { key } of limitFields) {
        if (enabled[key]) updates[key] = Number(limits[key])
      }
      for (const { key } of ipFields) {
        if (enabled[key]) {
          updates[key] = ipLists[key]
            .split('\n')
            .map((ip) => ip.trim())
            .filter(Boolean)
        }
      }
      if (enabled.expires_at) {
        updates.expires_at = neverExpires.value ? '' : new Date(expirationDate.value).toISOString()
      }

      submitting.value = true
      try {
        const result = await keysAPI.bulkUpdate(
          pendingKeys.value.map((key) => key.id),
          updates,
        )
        failures.value = result.failures.map(({ id, error }) => ({
          id,
          name: pendingKeys.value.find((key) => key.id === id)?.name ?? '',
          message: errorMessage(error),
        }))
        const failedIds = new Set(result.failures.map(({ id }) => id))
        pendingKeys.value = pendingKeys.value.filter((key) => failedIds.has(key.id))

        if (result.succeededIds.length) emit('updated', result.succeededIds)
        if (result.failures.length) {
          appStore.showError(
            t('keys.bulkEdit.partialFailure', {
              success: result.succeededIds.length,
              failed: result.failures.length,
            }),
          )
        } else {
          appStore.showSuccess(t('keys.bulkEdit.success', { count: result.succeededIds.length }))
          emit('close')
        }
      } catch (error) {
        appStore.showError(errorMessage(error))
      } finally {
        submitting.value = false
      }
    }

    const $ = ui.bindings({
      t,
      submitting,
      close,
      canSubmit,
      pendingKeys,
      submit,
      enabled,
      groupOptions,
      groupId,
      statusOptions,
      status,
      limitFields,
      limits,
      neverExpires,
      expirationDate,
      ipFields,
      ipLists,
      validationError,
      failures,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('keys.bulkEdit.title'),
          width: 'normal',
          closeOnEscape: !$.submitting,
          showCloseButton: !$.submitting,
          onClose: $.close,
          slots: {
            footer: () => (
              <>
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: '',
                      disabled: $.submitting,
                      onClick: $.close,
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      type: 'submit',
                      form: 'bulk-edit-keys-form',
                      className: '',
                      disabled: !$.canSubmit,
                      'data-test': 'submit',
                    })}
                  >
                    {ui.text(
                      $.submitting
                        ? $.t('keys.saving')
                        : $.t('keys.bulkEdit.apply', {
                            count: $.pendingKeys.length,
                          }),
                    )}
                  </LiquidButton>
                }
              </>
            ),
          },
        })}
      >
        {
          <form
            {...ui.dom({
              id: 'bulk-edit-keys-form',
              className: 'space-y-5',
              onSubmit: ui.event(['prevent'], $.submit),
            })}
          >
            {
              <div className="space-y-1 text-sm">
                {
                  <p className="font-medium text-gray-900 dark:text-white">
                    {ui.text(
                      $.t('keys.bulkEdit.selectedCount', {
                        count: $.pendingKeys.length,
                      }),
                    )}
                  </p>
                }
                {<p className="text-gray-500 dark:text-gray-400">{ui.text($.t('keys.bulkEdit.hint'))}</p>}
              </div>
            }
            {
              <fieldset {...ui.dom({ disabled: $.submitting, className: 'space-y-5' })}>
                {
                  <div className="space-y-2">
                    {
                      <label className="flex items-center gap-2 text-sm font-medium">
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                type: 'checkbox',
                                className:
                                  'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                'data-test': 'enable-group',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enabled.group_id,
                                ($next: any) => {
                                  $.enabled.group_id = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }{' '}
                        {ui.text($.t('keys.groupLabel'))}
                      </label>
                    }
                    {$.enabled.group_id ? (
                      <Select
                        {...ui.props({
                          options: $.groupOptions,
                          placeholder: $.t('keys.selectGroup'),
                          disabled: $.submitting,
                          'aria-label': $.t('keys.groupLabel'),
                          searchable: true,
                          'data-test': 'group-input',
                          modelValue: $.groupId,
                          onUpdateModelValue: ($next: any) => {
                            $.groupId = $next
                          },
                        })}
                      />
                    ) : null}
                  </div>
                }
                {
                  <div className="space-y-2">
                    {
                      <label className="flex items-center gap-2 text-sm font-medium">
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                type: 'checkbox',
                                className:
                                  'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                'data-test': 'enable-status',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enabled.status,
                                ($next: any) => {
                                  $.enabled.status = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }{' '}
                        {ui.text($.t('keys.statusLabel'))}
                      </label>
                    }
                    {$.enabled.status ? (
                      <Select
                        {...ui.props({
                          options: $.statusOptions,
                          disabled: $.submitting,
                          'aria-label': $.t('keys.statusLabel'),
                          'data-test': 'status-input',
                          modelValue: $.status,
                          onUpdateModelValue: ($next: any) => {
                            $.status = $next
                          },
                        })}
                      />
                    ) : null}
                  </div>
                }
                {ui.list($.limitFields, (field) => (
                  <div key={field.key} className="space-y-2">
                    {
                      <label className="flex items-center gap-2 text-sm font-medium">
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                type: 'checkbox',
                                className:
                                  'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                'data-test': `enable-${field.key}`,
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enabled[field.key],
                                ($next: any) => {
                                  $.enabled[field.key] = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }{' '}
                        {ui.text($.t(field.label))}
                      </label>
                    }
                    {$.enabled[field.key] ? (
                      <div>
                        {
                          <LiquidInput
                            {...ui.dom(
                              {
                                type: 'number',
                                min: '0',
                                step: 'any',
                                required: true,
                                className: 'input',
                                'aria-label': $.t(field.label),
                                'data-test': `${field.key}-input`,
                              },
                              ui.control(
                                'input',
                                'number',
                                $.limits[field.key],
                                ($next: any) => {
                                  $.limits[field.key] = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {<p className="input-hint">{ui.text($.t('keys.bulkEdit.limitHint'))}</p>}
                      </div>
                    ) : null}
                  </div>
                ))}
                {
                  <div className="space-y-2">
                    {
                      <label className="flex items-center gap-2 text-sm font-medium">
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                type: 'checkbox',
                                className:
                                  'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                'data-test': 'enable-expiration',
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enabled.expires_at,
                                ($next: any) => {
                                  $.enabled.expires_at = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }{' '}
                        {ui.text($.t('keys.expiration'))}
                      </label>
                    }
                    {$.enabled.expires_at ? (
                      <div className="space-y-2">
                        {
                          <label className="flex items-center gap-2 text-sm">
                            {
                              <LiquidCheckboxField
                                {...ui.props(
                                  {
                                    type: 'checkbox',
                                    className:
                                      'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                    'data-test': 'never-expires',
                                  },
                                  ui.control(
                                    'input',
                                    'checkbox',
                                    $.neverExpires,
                                    ($next: any) => {
                                      $.neverExpires = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }{' '}
                            {ui.text($.t('keys.noExpiration'))}
                          </label>
                        }
                        {!$.neverExpires ? (
                          <DateTimePicker
                            {...ui.props({
                              type: 'datetime-local',
                              required: true,
                              className: 'input',
                              'aria-label': $.t('keys.expirationDate'),
                              'data-test': 'expiration-input',
                              modelValue: $.expirationDate,
                              onUpdateModelValue: ($next: any) => {
                                $.expirationDate = $next
                              },
                            })}
                          />
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                }
                {ui.list($.ipFields, (field) => (
                  <div key={field.key} className="space-y-2">
                    {
                      <label className="flex items-center gap-2 text-sm font-medium">
                        {
                          <LiquidCheckboxField
                            {...ui.props(
                              {
                                type: 'checkbox',
                                className:
                                  'h-4 w-4 rounded border-gray-300 text-primary-600 focus:ring-primary-500',
                                'data-test': `enable-${field.key}`,
                              },
                              ui.control(
                                'input',
                                'checkbox',
                                $.enabled[field.key],
                                ($next: any) => {
                                  $.enabled[field.key] = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }{' '}
                        {ui.text($.t(field.label))}
                      </label>
                    }
                    {$.enabled[field.key] ? (
                      <div>
                        {
                          <LiquidTextarea
                            {...ui.dom(
                              {
                                rows: '3',
                                className: 'input font-mono text-sm',
                                'aria-label': $.t(field.label),
                                'data-test': `${field.key}-input`,
                              },
                              ui.control(
                                'textarea',
                                '',
                                $.ipLists[field.key],
                                ($next: any) => {
                                  $.ipLists[field.key] = $next
                                },
                                [],
                                undefined,
                              ),
                            )}
                          />
                        }
                        {<p className="input-hint">{ui.text($.t('keys.bulkEdit.ipHint'))}</p>}
                      </div>
                    ) : null}
                  </div>
                ))}
              </fieldset>
            }
            {$.validationError ? (
              <p role="alert" className="text-sm text-red-600 dark:text-red-400">
                {ui.text($.validationError)}
              </p>
            ) : null}
            {$.failures.length ? (
              <div role="alert" className="space-y-2 text-sm text-red-600 dark:text-red-400">
                {<p>{ui.text($.t('keys.bulkEdit.failureHint'))}</p>}
                {
                  <ul className="max-h-40 space-y-1 overflow-y-auto">
                    {ui.list($.failures, (failure) => (
                      <li key={failure.id} className="break-words">
                        {' #'}
                        {ui.text(failure.id)} {ui.text(failure.name)}
                        {': '}
                        {ui.text(failure.message)}
                      </li>
                    ))}
                  </ul>
                }
              </div>
            ) : null}
          </form>
        }
      </BaseDialog>
    )
  },
)
