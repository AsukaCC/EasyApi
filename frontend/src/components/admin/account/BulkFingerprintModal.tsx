import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import FingerprintScheduleWindow from './FingerprintScheduleWindow'
import { extractApiErrorMessage } from '@/utils/apiError'
import {
  fingerprintDailyLimit,
  getFingerprintKeys,
  getFingerprintModels,
  getFingerprintSchedule,
  setFingerprintSchedule,
  type FingerprintKey,
  type FingerprintModel,
  type FingerprintProtocol,
  type FingerprintSchedule,
} from '@/api/admin/modelFingerprint'
import './BulkFingerprintModal.css'

import * as ui from '@/ui/view'

export default ui.view('BulkFingerprintModal', ['targets'], ['onClose', 'onSaved'], [], (ctx) => {
  type Target = { id: string; name: string }
  const props = ctx.inputs<{ targets: Target[] }>()
  const emit = ctx.events<{ close: []; saved: [ids: string[]] }>()
  const { t } = useI18n()
  const mode = ref<'enable' | 'disable'>('enable')
  const reference = ref(props.targets[0]?.id || '')
  const keys = ref<FingerprintKey[]>([])
  const keyId = ref('')
  const loadingKeys = ref(false)
  const keyError = ref(false)
  const keyRetry = ref(0)
  const modelRetry = ref(0)
  const models = ref<FingerprintModel[]>([])
  const modelId = ref('')
  const loadingModels = ref(false)
  const modelError = ref('')
  const protocol = ref<FingerprintProtocol>('auto')
  const protocols = computed(() => [
    { value: 'auto', label: t('admin.accounts.fingerprint.autoProtocol') },
    { value: 'chat', label: 'OpenAI Chat Completions' },
    { value: 'anthropic', label: 'Anthropic Messages' },
  ])
  const effort = ref('')
  const efforts = computed(() => [
    { value: '', label: t('admin.accounts.fingerprint.defaultEffort') },
    ...(models.value.find((model) => model.id === modelId.value)?.reasoning_levels || []).map((value) => ({
      value,
      label: value,
    })),
  ])
  const startHour = ref('0')
  const endHour = ref('24')
  const timezone = 'Asia/Shanghai'
  const testsPerDay = ref(24)
  const limit = computed(() => fingerprintDailyLimit(startHour.value, endHour.value))
  const validFrequency = computed(
    () => Number.isInteger(testsPerDay.value) && testsPerDay.value >= 1 && testsPerDay.value <= limit.value,
  )
  const saving = ref(false)
  const results = ref<(Target & { error?: string })[]>([])
  const failures = ref(0)
  const canApply = computed(
    () =>
      !saving.value &&
      !results.value.length &&
      props.targets.length > 0 &&
      (mode.value === 'disable' ||
        (validFrequency.value && keyId.value && modelId.value && !loadingKeys.value && !loadingModels.value)),
  )
  const errors = computed(() => ({
    UNSUPPORTED_FINGERPRINT_ACCOUNT: t('admin.accounts.fingerprint.unsupportedAccount'),
    FINGERPRINT_API_KEY_PLATFORM: t('admin.accounts.fingerprint.bulk.groupMismatch'),
    INVALID_MODEL: t('admin.accounts.fingerprint.bulk.modelMismatch'),
    INVALID_REASONING_EFFORT: t('admin.accounts.fingerprint.bulk.effortMismatch'),
    INVALID_PROTOCOL: t('admin.accounts.fingerprint.bulk.protocolMismatch'),
  }))

  watch(
    [reference, keyRetry],
    async ([id], _, onCleanup) => {
      let stale = false
      onCleanup(() => {
        stale = true
      })
      keyId.value = ''
      keys.value = []
      keyError.value = false
      protocol.value = 'auto'
      if (!id) return
      loadingKeys.value = true
      try {
        const items = await getFingerprintKeys(id)
        if (!stale) keys.value = items
      } catch {
        if (!stale) keyError.value = true
      } finally {
        if (!stale) loadingKeys.value = false
      }
    },
    { immediate: true },
  )

  watch([keyId, modelRetry], async ([key], _, onCleanup) => {
    const controller = new AbortController()
    onCleanup(() => controller.abort())
    modelId.value = ''
    models.value = []
    modelError.value = ''
    loadingModels.value = Boolean(key)
    if (!key) return
    try {
      const items = await getFingerprintModels(reference.value, key, controller.signal)
      if (!controller.signal.aborted) models.value = items
    } catch (err) {
      if (!controller.signal.aborted)
        modelError.value = extractApiErrorMessage(
          err,
          t('admin.accounts.fingerprint.loadFailed'),
          errors.value,
        )
    } finally {
      if (!controller.signal.aborted) loadingModels.value = false
    }
  })
  watch(modelId, () => {
    effort.value = ''
  })

  function close() {
    if (!saving.value) emit('close')
  }

  async function apply() {
    if (!canApply.value) return
    saving.value = true
    const schedule: FingerprintSchedule = {
      enabled: mode.value === 'enable',
      tests_per_day: testsPerDay.value,
      time_window: { start_hour: Number(startHour.value), end_hour: Number(endHour.value), timezone },
      options: {
        api_key_id: keyId.value,
        model_id: modelId.value,
        protocol: protocol.value,
        reasoning_effort: effort.value,
      },
    }
    // The regular schedule endpoint validates the key, group, protocol and model for each account.
    const queue = props.targets.values()
    const saved: string[] = []
    async function worker() {
      for (const target of queue) {
        try {
          if (schedule.enabled) {
            await setFingerprintSchedule(target.id, schedule)
          } else {
            const current = await getFingerprintSchedule(target.id)
            if (current.enabled) await setFingerprintSchedule(target.id, { ...current, enabled: false })
          }
          saved.push(target.id)
          results.value.push(target)
        } catch (err) {
          failures.value++
          results.value.push({
            ...target,
            error: extractApiErrorMessage(err, t('admin.accounts.fingerprint.scheduleFailed'), errors.value),
          })
        }
      }
    }
    try {
      await Promise.all(Array.from({ length: Math.min(4, props.targets.length) }, worker))
      emit('saved', saved)
    } finally {
      saving.value = false
    }
  }

  const $ = ui.bindings({
    t,
    saving,
    close,
    canApply,
    apply,
    results,
    mode,
    reference,
    keys,
    loadingKeys,
    keyId,
    keyError,
    protocols,
    protocol,
    models,
    loadingModels,
    modelId,
    modelError,
    keyRetry,
    modelRetry,
    efforts,
    effort,
    timezone,
    startHour,
    endHour,
    testsPerDay,
    limit,
    validFrequency,
    failures,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-5565bf56c': '',
        show: true,
        title: $.t('admin.accounts.fingerprint.bulk.title'),
        width: 'normal',
        showCloseButton: !$.saving,
        closeOnEscape: !$.saving,
        closeOnClickOutside: !$.saving,
        onClose: $.close,
        slots: {
          footer: () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-5565bf56c': '',
                    variant: 'outline',
                    type: 'button',
                    className: 'btn btn-secondary',
                    disabled: $.saving,
                    onClick: $.close,
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              }
              {!$.results.length || $.saving ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-5565bf56c': '',
                    type: 'button',
                    className: 'btn btn-primary',
                    disabled: !$.canApply,
                    onClick: $.apply,
                  })}
                >
                  {ui.text(
                    $.saving
                      ? $.t('common.loading')
                      : $.t('admin.accounts.fingerprint.bulk.apply', {
                          count: ctx.props.targets.length,
                        }),
                  )}
                </LiquidButton>
              ) : null}
            </>
          ),
        },
      })}
    >
      {
        <div data-s-5565bf56c="" className="bulk-fingerprint">
          {
            <strong data-s-5565bf56c="">
              {ui.text(
                $.t('admin.accounts.bulkActions.selected', {
                  count: ctx.props.targets.length,
                }),
              )}
            </strong>
          }
          {!$.results.length && !$.saving ? (
            <>
              {
                <div data-s-5565bf56c="" className="modes">
                  {
                    <label data-s-5565bf56c="">
                      {
                        <input
                          {...ui.dom(
                            { 'data-s-5565bf56c': '', type: 'radio', value: 'enable' },
                            ui.control(
                              'input',
                              'radio',
                              $.mode,
                              ($next: any) => {
                                $.mode = $next
                              },
                              [],
                              'enable',
                            ),
                          )}
                        />
                      }{' '}
                      {ui.text($.t('admin.accounts.fingerprint.bulk.enable'))}
                    </label>
                  }
                  {
                    <label data-s-5565bf56c="">
                      {
                        <input
                          {...ui.dom(
                            { 'data-s-5565bf56c': '', type: 'radio', value: 'disable' },
                            ui.control(
                              'input',
                              'radio',
                              $.mode,
                              ($next: any) => {
                                $.mode = $next
                              },
                              [],
                              'disable',
                            ),
                          )}
                        />
                      }{' '}
                      {ui.text($.t('admin.accounts.fingerprint.bulk.disable'))}
                    </label>
                  }
                </div>
              }
              {$.mode === 'disable' ? (
                <p data-s-5565bf56c="" className="input-hint">
                  {ui.text($.t('admin.accounts.fingerprint.bulk.keepOptions'))}
                </p>
              ) : (
                <>
                  {
                    <p data-s-5565bf56c="" className="input-hint">
                      {ui.text($.t('admin.accounts.fingerprint.bulk.hint'))}
                    </p>
                  }
                  {
                    <label data-s-5565bf56c="" className="input-label">
                      {ui.text($.t('admin.accounts.fingerprint.bulk.reference'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        options: ctx.props.targets,
                        valueKey: 'id',
                        labelKey: 'name',
                        searchable: true,
                        modelValue: $.reference,
                        onUpdateModelValue: ($next: any) => {
                          $.reference = $next
                        },
                      })}
                    />
                  }
                  {
                    <label data-s-5565bf56c="" className="input-label">
                      {ui.text($.t('admin.accounts.fingerprint.apiKey'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        options: $.keys,
                        valueKey: 'id',
                        labelKey: 'name',
                        searchable: true,
                        disabled: $.loadingKeys,
                        modelValue: $.keyId,
                        onUpdateModelValue: ($next: any) => {
                          $.keyId = $next
                        },
                      })}
                    />
                  }
                  {$.keyError ? (
                    <p data-s-5565bf56c="" role="alert">
                      {ui.text($.t('admin.accounts.fingerprint.keysFailed'))}
                    </p>
                  ) : !$.loadingKeys && !$.keys.length ? (
                    <p data-s-5565bf56c="" className="input-hint">
                      {ui.text($.t('admin.accounts.fingerprint.noKeys'))}
                    </p>
                  ) : null}
                  {
                    <label data-s-5565bf56c="" className="input-label">
                      {ui.text($.t('admin.accounts.fingerprint.protocol'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        options: $.protocols,
                        modelValue: $.protocol,
                        onUpdateModelValue: ($next: any) => {
                          $.protocol = $next
                        },
                      })}
                    />
                  }
                  {
                    <label data-s-5565bf56c="" className="input-label">
                      {ui.text($.t('admin.accounts.selectTestModel'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        options: $.models,
                        valueKey: 'id',
                        labelKey: 'display_name',
                        searchable: true,
                        disabled: !$.keyId || $.loadingModels,
                        placeholder: $.loadingModels
                          ? $.t('common.loading')
                          : $.t('admin.accounts.selectTestModel'),
                        modelValue: $.modelId,
                        onUpdateModelValue: ($next: any) => {
                          $.modelId = $next
                        },
                      })}
                    />
                  }
                  {$.modelError ? (
                    <p data-s-5565bf56c="" role="alert">
                      {ui.text($.modelError)}
                    </p>
                  ) : $.keyId && !$.loadingModels && !$.models.length ? (
                    <p data-s-5565bf56c="" className="input-hint">
                      {ui.text($.t('admin.accounts.fingerprint.noModels'))}
                    </p>
                  ) : null}
                  {$.modelError || $.keyError ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        type: 'button',
                        className: 'btn btn-secondary btn-sm',
                        onClick: () => {
                          $.keyError ? $.keyRetry++ : $.modelRetry++
                        },
                      })}
                    >
                      {ui.text($.t('common.retry'))}
                    </LiquidButton>
                  ) : null}
                  {
                    <label data-s-5565bf56c="" className="input-label">
                      {ui.text($.t('admin.accounts.fingerprint.effort'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        options: $.efforts,
                        disabled: !$.modelId,
                        modelValue: $.effort,
                        onUpdateModelValue: ($next: any) => {
                          $.effort = $next
                        },
                      })}
                    />
                  }
                  {
                    <FingerprintScheduleWindow
                      {...ui.props({
                        'data-s-5565bf56c': '',
                        timezone: $.timezone,
                        disabled: false,
                        startHour: $.startHour,
                        onUpdateStartHour: ($next: any) => {
                          $.startHour = $next
                        },
                        endHour: $.endHour,
                        onUpdateEndHour: ($next: any) => {
                          $.endHour = $next
                        },
                        testsPerDay: $.testsPerDay,
                        onUpdateTestsPerDay: ($next: any) => {
                          $.testsPerDay = $next
                        },
                      })}
                    />
                  }
                  {!$.validFrequency ? (
                    <p data-s-5565bf56c="" role="alert">
                      {ui.text(
                        $.t('admin.accounts.fingerprint.invalidFrequency', {
                          max: $.limit,
                        }),
                      )}
                    </p>
                  ) : null}
                  {
                    <p data-s-5565bf56c="" className="input-hint">
                      {ui.text($.t('admin.accounts.fingerprint.samples'))}
                    </p>
                  }
                </>
              )}
            </>
          ) : (
            <>
              {
                <p data-s-5565bf56c="" role="status">
                  {ui.text(
                    $.t('admin.accounts.fingerprint.bulk.progress', {
                      success: $.results.length - $.failures,
                      failed: $.failures,
                      total: ctx.props.targets.length,
                    }),
                  )}
                </p>
              }
              {
                <ul data-s-5565bf56c="" className="results">
                  {ui.list($.results, (row) => (
                    <li
                      key={row.id}
                      {...ui.dom({
                        'data-s-5565bf56c': '',
                        className: {
                          failed: row.error,
                        },
                      })}
                    >
                      {ui.text(row.name)}
                      {' · '}
                      {ui.text(row.error || $.t('admin.accounts.fingerprint.bulk.done'))}
                    </li>
                  ))}
                </ul>
              }
            </>
          )}
        </div>
      }
    </BaseDialog>
  )
})
