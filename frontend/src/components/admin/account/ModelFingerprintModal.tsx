import { LiquidButton, LiquidCheckboxField } from '@/components/liquid'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { RouterLink } from '@/router/navigation'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import { Icon } from '@/components/icons'
import {
  cancelModelFingerprint,
  fingerprintDailyLimit,
  isModelFingerprintPending,
  getFingerprintKeys,
  getFingerprintModels,
  getFingerprintHistory,
  getFingerprintSchedule,
  setFingerprintSchedule,
  startModelFingerprint,
  type FingerprintKey,
  type FingerprintOptions,
  type FingerprintProtocol,
  type FingerprintModel,
  type FingerprintHistory,
  type ModelFingerprintSnapshot,
} from '@/api/admin/modelFingerprint'
import { useModelFingerprint } from '@/composables/useModelFingerprint'
import type { Account } from '@/types'
import FingerprintScheduleWindow from './FingerprintScheduleWindow'
import { extractApiErrorMessage } from '@/utils/apiError'
import ModelFingerprintResult from './ModelFingerprintResult'
import './ModelFingerprintModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelFingerprintModal',
  ['show', 'account', 'mode'],
  ['onClose', 'onUpdate'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; account: Account | null; mode?: 'run' | 'schedule' | 'details' }>()
    const emit = ctx.events<{
      close: []
      update: [accountId: string, snapshot: ModelFingerprintSnapshot | null]
    }>()
    const { t } = useI18n()
    const selectedKeyId = ref('')
    const accountId = computed(() => (props.show ? props.account?.id || null : null))
    const { snapshot, pollingError, track, refresh } = useModelFingerprint(accountId, (value) => {
      if (accountId.value) emit('update', accountId.value, value)
    })
    const models = ref<FingerprintModel[]>([])
    const keys = ref<FingerprintKey[]>([])
    const keyError = ref(false)
    const loadingKeys = ref(false)
    const savedOptions = ref<FingerprintOptions | null>(null)
    // API key / upstream accounts choose the JSON probe format; every other credential
    // type (OAuth, setup token, Bedrock, Vertex) is sampled through its native transport.
    const nativeAccount = computed(
      () => !!props.account && props.account.type !== 'apikey' && props.account.type !== 'upstream',
    )
    const defaultProtocol = (): FingerprintProtocol => (nativeAccount.value ? 'native' : 'auto')
    const protocol = ref<FingerprintProtocol>(defaultProtocol())
    const effort = ref('')
    const protocolLabels = computed<Record<string, string>>(() => ({
      auto: t('admin.accounts.fingerprint.autoProtocol'),
      chat: 'OpenAI Chat Completions',
      anthropic: 'Anthropic Messages',
      native: t('admin.accounts.fingerprint.nativeProtocol'),
    }))
    const protocolOptions = computed(() =>
      (nativeAccount.value ? ['native'] : ['auto', 'chat', 'anthropic']).map((value) => ({
        value,
        label: protocolLabels.value[value],
      })),
    )
    const protocolLabel = (value?: string) => (value && protocolLabels.value[value]) || '-'
    const modelErrorMessages = computed<Record<string, string>>(() => ({
      UNSUPPORTED_FINGERPRINT_ACCOUNT: t('admin.accounts.fingerprint.unsupportedAccount'),
    }))
    const effortOptions = computed(() => [
      { value: '', label: t('admin.accounts.fingerprint.defaultEffort') },
      ...(models.value.find((item) => item.id === selectedModel.value)?.reasoning_levels || []).map(
        (value) => ({ value, label: value }),
      ),
    ])
    const scheduleEnabled = ref(false)
    const startHour = ref('0')
    const endHour = ref('24')
    const testsPerDay = ref(24)
    const maxTestsPerDay = computed(() => fingerprintDailyLimit(startHour.value, endHour.value))
    const scheduleTimezone = ref('Asia/Shanghai')
    const loadingSchedule = ref(false)
    const savingSchedule = ref(false)
    const nextRunAt = ref('')
    const scheduleMessage = ref('')
    const scheduleFailed = ref(false)
    const loadingHistory = ref(false)
    const historyError = ref(false)
    const history = ref<FingerprintHistory>({ items: [], total: 0, page: 1, page_size: 10 })
    const viewedSnapshot = ref<ModelFingerprintSnapshot | null>(null)
    const resultElement = ref<HTMLElement | null>(null)
    function viewHistory(value: ModelFingerprintSnapshot) {
      viewedSnapshot.value = value
      resultElement.value?.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
    }
    const historyColumns = computed(() => [
      { key: 'started_at', label: t('admin.accounts.fingerprint.time') },
      { key: 'model', label: t('admin.accounts.selectTestModel') },
      { key: 'protocol', label: t('admin.accounts.fingerprint.protocolEffort') },
      { key: 'source', label: t('admin.accounts.fingerprint.source') },
      { key: 'result', label: t('admin.accounts.fingerprint.attribution') },
    ])
    const selectedModel = ref('')
    const loadingModels = ref(false)
    const loadError = ref('')
    const modelRetry = ref(0)
    const starting = ref(false)
    const submitError = ref('')
    const cancelling = ref(false)
    const busy = computed(() => isModelFingerprintPending(snapshot.value))
    watch(
      selectedModel,
      (_value, previous) => {
        if (previous) effort.value = ''
      },
      { flush: 'sync' },
    )

    let historyGeneration = 0
    async function loadHistory(page = 1) {
      const id = accountId.value
      const generation = ++historyGeneration
      if (!id) return
      loadingHistory.value = true
      historyError.value = false
      try {
        const result = await getFingerprintHistory(id, page)
        if (generation === historyGeneration && id === accountId.value) history.value = result
        if (
          viewedSnapshot.value &&
          Date.now() - Date.parse(viewedSnapshot.value.started_at) >= 24 * 60 * 60 * 1000
        )
          viewedSnapshot.value = null
      } catch {
        if (generation === historyGeneration && id === accountId.value) historyError.value = true
      } finally {
        if (generation === historyGeneration) loadingHistory.value = false
      }
    }

    async function saveSchedule() {
      const id = accountId.value
      if (
        !id ||
        savingSchedule.value ||
        (scheduleEnabled.value &&
          (!selectedKeyId.value ||
            !selectedModel.value ||
            loadingModels.value ||
            loadError.value ||
            keyError.value))
      )
        return
      if (
        !Number.isInteger(testsPerDay.value) ||
        testsPerDay.value < 1 ||
        testsPerDay.value > maxTestsPerDay.value
      ) {
        scheduleFailed.value = true
        scheduleMessage.value = t('admin.accounts.fingerprint.invalidFrequency', {
          max: maxTestsPerDay.value,
        })
        return
      }
      savingSchedule.value = true
      scheduleMessage.value = ''
      try {
        const result = await setFingerprintSchedule(id, {
          enabled: scheduleEnabled.value,
          tests_per_day: testsPerDay.value,
          time_window: {
            start_hour: Number(startHour.value),
            end_hour: Number(endHour.value),
            timezone: scheduleTimezone.value,
          },
          options: {
            api_key_id: selectedKeyId.value,
            model_id: selectedModel.value,
            protocol: protocol.value,
            reasoning_effort: effort.value,
          },
        })
        if (id !== accountId.value) return
        nextRunAt.value = result.enabled ? result.next_run_at || '' : ''
        scheduleFailed.value = false
        scheduleMessage.value = t('admin.accounts.fingerprint.scheduleSaved')
      } catch (error) {
        if (id !== accountId.value) return
        scheduleFailed.value = true
        scheduleMessage.value = extractApiErrorMessage(error, t('admin.accounts.fingerprint.scheduleFailed'))
      } finally {
        savingSchedule.value = false
      }
    }

    watch(
      accountId,
      async (id, _, onCleanup) => {
        let stale = false
        onCleanup(() => {
          stale = true
        })
        models.value = []
        keys.value = []
        selectedKeyId.value = ''
        savedOptions.value = null
        keyError.value = false
        viewedSnapshot.value = null
        selectedModel.value = ''
        loadError.value = ''
        submitError.value = ''
        protocol.value = defaultProtocol()
        effort.value = ''
        scheduleEnabled.value = false
        startHour.value = '0'
        endHour.value = '24'
        testsPerDay.value = 24
        scheduleTimezone.value = 'Asia/Shanghai'
        nextRunAt.value = ''
        scheduleMessage.value = ''
        historyGeneration++
        scheduleFailed.value = false
        history.value = { items: [], total: 0, page: 1, page_size: 10 }
        loadingKeys.value = Boolean(id)
        loadingSchedule.value = Boolean(id)
        if (!id) return
        loadingSchedule.value = true
        const schedulePromise = getFingerprintSchedule(id)
          .then((value) => {
            if (stale) return
            scheduleEnabled.value = value.enabled
            startHour.value = String(value.time_window?.start_hour ?? 0)
            endHour.value = String(value.time_window?.end_hour ?? 24)
            testsPerDay.value = value.tests_per_day || Number(endHour.value) - Number(startHour.value)
            scheduleTimezone.value = value.time_window?.timezone || 'Asia/Shanghai'
            nextRunAt.value = value.enabled ? value.next_run_at || '' : ''
            savedOptions.value = value.options
            return value
          })
          .catch(() => {
            if (!stale) {
              scheduleFailed.value = true
              scheduleMessage.value = t('admin.accounts.fingerprint.scheduleFailed')
            }
          })
          .finally(() => {
            if (!stale) loadingSchedule.value = false
          })
        void loadHistory()
        try {
          const [items, schedule] = await Promise.all([getFingerprintKeys(id), schedulePromise])
          if (stale) return
          keys.value = items
          const savedKey = schedule?.options?.api_key_id
          selectedKeyId.value = savedKey ? items.find((item) => item.id === savedKey)?.id || '' : ''
          if (schedule?.enabled && !selectedKeyId.value) {
            scheduleFailed.value = true
            scheduleMessage.value = t('admin.accounts.fingerprint.scheduleKeyRequired')
          }
        } catch {
          if (!stale) keyError.value = true
        } finally {
          if (!stale) loadingKeys.value = false
        }
      },
      { immediate: true },
    )

    watch(
      [accountId, selectedKeyId, modelRetry],
      async ([id, keyID], _, onCleanup) => {
        let stale = false
        onCleanup(() => {
          stale = true
        })
        models.value = []
        selectedModel.value = ''
        loadError.value = ''
        loadingModels.value = Boolean(id && keyID)
        if (!id || !keyID) return
        try {
          const items = await getFingerprintModels(id, keyID)
          if (stale) return
          models.value = items
          const previous = (props.account?.extra?.model_fingerprint as ModelFingerprintSnapshot | undefined)
            ?.model
          selectedModel.value =
            models.value.find((item) => item.id === previous)?.id || models.value[0]?.id || ''
          const options = savedOptions.value
          if (options && (!options.api_key_id || options.api_key_id === keyID) && options.model_id) {
            selectedModel.value =
              models.value.find((item) => item.id === options.model_id)?.id || selectedModel.value
            protocol.value = nativeAccount.value
              ? 'native'
              : options.protocol && options.protocol !== 'native'
                ? options.protocol
                : 'auto'
            effort.value = effortOptions.value.some((item) => item.value === options.reasoning_effort)
              ? options.reasoning_effort
              : ''
          }
        } catch (error) {
          if (!stale)
            loadError.value = extractApiErrorMessage(
              error,
              t('admin.accounts.fingerprint.loadFailed'),
              modelErrorMessages.value,
            )
        } finally {
          if (!stale) loadingModels.value = false
        }
      },
      { immediate: true },
    )

    async function start() {
      const id = accountId.value
      if (
        !id ||
        !selectedKeyId.value ||
        keyError.value ||
        loadError.value ||
        loadingModels.value ||
        busy.value ||
        starting.value ||
        !selectedModel.value
      )
        return
      starting.value = true
      viewedSnapshot.value = null
      submitError.value = ''
      try {
        const value = await startModelFingerprint(id, selectedModel.value, {
          api_key_id: selectedKeyId.value,
          protocol: protocol.value,
          reasoning_effort: effort.value,
        })
        if (accountId.value === id) track(value)
        else emit('update', id, value)
        if (accountId.value === id) void loadHistory()
      } catch (error) {
        if (accountId.value === id)
          submitError.value = extractApiErrorMessage(error, t('admin.accounts.fingerprint.startFailed'))
      } finally {
        starting.value = false
      }
    }
    async function cancelTest() {
      const id = accountId.value
      const job = snapshot.value
      if (!id || !job || !busy.value || cancelling.value) return
      cancelling.value = true
      submitError.value = ''
      try {
        const value = await cancelModelFingerprint(id, job.id)
        if (accountId.value === id) {
          viewedSnapshot.value = null
          track(value)
          void loadHistory()
        } else emit('update', id, value)
      } catch (error) {
        if (accountId.value === id)
          submitError.value = extractApiErrorMessage(error, t('admin.accounts.fingerprint.cancelFailed'))
      } finally {
        cancelling.value = false
      }
    }
    watch(
      () => snapshot.value?.status,
      (status, previous) => {
        if (previous && status !== previous) void loadHistory()
      },
    )
    const historyTimer = setInterval(() => {
      if (accountId.value && !document.hidden) {
        void loadHistory(history.value.page)
        if (scheduleEnabled.value && !busy.value) void refresh()
      }
    }, 30000)
    onUnmounted(() => {
      clearInterval(historyTimer)
      historyGeneration++
    })

    const $ = ui.bindings({
      t,
      emit,
      cancelling,
      cancelTest,
      busy,
      selectedKeyId,
      keyError,
      loadError,
      selectedModel,
      loadingModels,
      starting,
      pollingError,
      start,
      snapshot,
      keys,
      savingSchedule,
      loadingKeys,
      protocolOptions,
      nativeAccount,
      protocol,
      models,
      modelRetry,
      effortOptions,
      effort,
      loadingSchedule,
      scheduleEnabled,
      accountId,
      saveSchedule,
      scheduleTimezone,
      startHour,
      endHour,
      testsPerDay,
      nextRunAt,
      scheduleFailed,
      scheduleMessage,
      viewedSnapshot,
      submitError,
      historyError,
      historyColumns,
      history,
      loadingHistory,
      viewHistory,
      protocolLabel,
      loadHistory,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          'data-s-3191ab599': '',
          show: ctx.props.show,
          title: $.t(ctx.props.mode === 'schedule' ? 'admin.accounts.monitor.settings' : 'admin.accounts.fingerprint.title'),
          width: 'wide',
          onClose: () => {
            $.emit('close')
          },
          slots: {
            footer: () => (
              <>
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-3191ab599': '',
                      variant: 'outline',
                      className: '',
                      onClick: () => {
                        $.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('common.close'))}
                  </LiquidButton>
                }
                {$.busy ? (
                  <LiquidButton
                    {...ui.props({
                      'data-s-3191ab599': '',
                      variant: 'outline',
                      type: 'button',
                      className: '',
                      disabled: $.cancelling,
                      onClick: $.cancelTest,
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-3191ab599': '', name: 'x', size: 'sm' })} />}
                    {ui.text($.t('admin.accounts.fingerprint.cancelTest'))}
                  </LiquidButton>
                ) : null}
                {ctx.props.mode !== 'schedule' && (
                  <LiquidButton
                    {...ui.props({
                      'data-s-3191ab599': '',
                      className: '',
                      disabled:
                        !$.selectedKeyId ||
                        $.keyError ||
                        !!$.loadError ||
                        !$.selectedModel ||
                        $.loadingModels ||
                        $.busy ||
                        $.starting ||
                        $.pollingError,
                      onClick: $.start,
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          'data-s-3191ab599': '',
                          name: $.busy || $.starting ? 'clock' : 'play',
                          size: 'sm',
                        })}
                      />
                    }{' '}
                    {ui.text(
                      $.busy
                        ? $.t(
                            $.snapshot?.status === 'running'
                              ? 'admin.accounts.fingerprint.inBackground'
                              : 'admin.accounts.fingerprint.queued',
                          )
                        : $.t('admin.accounts.fingerprint.start'),
                    )}
                  </LiquidButton>
                )}
              </>
            ),
          },
        })}
      >
        {
          <div data-s-3191ab599="" className="fingerprint-dialog">
            {
              <div data-s-3191ab599="" className="fingerprint-account">
                {ui.text(ctx.props.account?.name)}
              </div>
            }
            {
              <label data-s-3191ab599="" className="fingerprint-label">
                {ui.text($.t('admin.accounts.fingerprint.apiKey'))}
              </label>
            }
            {
              <Select
                {...ui.props({
                  'data-s-3191ab599': '',
                  options: $.keys,
                  valueKey: 'id',
                  labelKey: 'name',
                  searchable: true,
                  disabled: $.busy || $.starting || $.savingSchedule || $.loadingKeys,
                  modelValue: $.selectedKeyId,
                  onUpdateModelValue: ($next: any) => {
                    $.selectedKeyId = $next
                  },
                })}
              />
            }
            {$.keyError ? (
              <p data-s-3191ab599="" className="fingerprint-error" role="alert">
                {ui.text($.t('admin.accounts.fingerprint.keysFailed'))}
              </p>
            ) : !$.loadingKeys && !$.keys.length ? (
              <p data-s-3191ab599="" className="fingerprint-note">
                {ui.text($.t('admin.accounts.fingerprint.noKeys'))}
              </p>
            ) : null}
            {
              <label data-s-3191ab599="" className="fingerprint-label">
                {ui.text($.t('admin.accounts.fingerprint.protocol'))}
              </label>
            }
            {
              <Select
                {...ui.props({
                  'data-s-3191ab599': '',
                  options: $.protocolOptions,
                  disabled: $.busy || $.starting || $.nativeAccount,
                  modelValue: $.protocol,
                  onUpdateModelValue: ($next: any) => {
                    $.protocol = $next
                  },
                })}
              />
            }
            {$.nativeAccount ? (
              <p data-s-3191ab599="" className="fingerprint-note">
                {ui.text($.t('admin.accounts.fingerprint.nativeProtocolHint'))}
              </p>
            ) : null}
            {
              <label data-s-3191ab599="" className="fingerprint-label">
                {ui.text($.t('admin.accounts.selectTestModel'))}
              </label>
            }
            {
              <Select
                {...ui.props({
                  'data-s-3191ab599': '',
                  options: $.models,
                  valueKey: 'id',
                  labelKey: 'display_name',
                  searchable: true,
                  disabled: !$.selectedKeyId || $.loadingModels || $.busy || $.starting,
                  placeholder: $.loadingModels
                    ? $.t('common.loading')
                    : $.t('admin.accounts.selectTestModel'),
                  modelValue: $.selectedModel,
                  onUpdateModelValue: ($next: any) => {
                    $.selectedModel = $next
                  },
                })}
              />
            }
            {$.loadError ? (
              <div data-s-3191ab599="" className="fingerprint-model-error">
                {
                  <p data-s-3191ab599="" className="fingerprint-error" role="alert">
                    {ui.text($.loadError)}
                  </p>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-3191ab599': '',
                      variant: 'outline',
                      size: 'sm',
                      type: 'button',
                      className: '',
                      title: $.t('common.retry'),
                      'aria-label': $.t('common.retry'),
                      disabled: $.loadingModels || $.busy || $.starting,
                      onClick: () => {
                        $.modelRetry++
                      },
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-3191ab599': '', name: 'refresh', size: 'sm' })} />}
                  </LiquidButton>
                }
              </div>
            ) : $.selectedKeyId && !$.loadingModels && !$.models.length ? (
              <p data-s-3191ab599="" className="fingerprint-note">
                {ui.text($.t('admin.accounts.fingerprint.noModels'))}
              </p>
            ) : null}
            {
              <label data-s-3191ab599="" className="fingerprint-label">
                {ui.text($.t('admin.accounts.fingerprint.effort'))}
              </label>
            }
            {
              <Select
                {...ui.props({
                  'data-s-3191ab599': '',
                  options: $.effortOptions,
                  disabled: $.busy || $.starting || $.loadingModels,
                  modelValue: $.effort,
                  onUpdateModelValue: ($next: any) => {
                    $.effort = $next
                  },
                })}
              />
            }
            {ctx.props.mode !== 'run' && (
              <div data-s-3191ab599="" className="fingerprint-schedule">
                {
                  <label data-s-3191ab599="">
                    {
                      <LiquidCheckboxField
                        {...ui.props(
                          {
                            'data-s-3191ab599': '',
                            type: 'checkbox',
                            disabled: $.savingSchedule || $.loadingSchedule,
                          },
                          ui.control(
                            'input',
                            'checkbox',
                            $.scheduleEnabled,
                            ($next: any) => {
                              $.scheduleEnabled = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }{' '}
                    {ui.text($.t('admin.accounts.fingerprint.schedule'))}
                  </label>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-3191ab599': '',
                      variant: 'outline',
                      size: 'sm',
                      type: 'button',
                      className: '',
                      disabled:
                        $.savingSchedule ||
                        $.loadingSchedule ||
                        !$.accountId ||
                        ($.scheduleEnabled &&
                          (!$.selectedKeyId ||
                            !$.selectedModel ||
                            !!$.loadError ||
                            $.loadingModels ||
                            $.keyError)),
                      onClick: $.saveSchedule,
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-3191ab599': '', name: 'check', size: 'sm' })} />}
                    {ui.text($.t('common.save'))}
                  </LiquidButton>
                }
              </div>
            )}
            {ctx.props.mode !== 'run' && $.scheduleEnabled ? (
              <FingerprintScheduleWindow
                {...ui.props({
                  'data-s-3191ab599': '',
                  timezone: $.scheduleTimezone,
                  disabled: $.savingSchedule || $.loadingSchedule,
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
            ) : null}
            {ctx.props.mode !== 'run' && $.nextRunAt ? (
              <p data-s-3191ab599="" className="fingerprint-note">
                {ui.text($.t('admin.accounts.fingerprint.nextRun'))}{' '}
                {ui.text(new Date($.nextRunAt).toLocaleString())}
              </p>
            ) : null}
            {$.scheduleMessage ? (
              <p
                {...ui.dom({
                  'data-s-3191ab599': '',
                  className: $.scheduleFailed ? 'fingerprint-error' : 'fingerprint-note',
                  role: 'status',
                })}
              >
                {ui.text($.scheduleMessage)}
              </p>
            ) : null}
            {
              <div data-s-3191ab599="" className="fingerprint-meta">
                {<span data-s-3191ab599="">{ui.text($.t('admin.accounts.fingerprint.samples'))}</span>}
                {<span data-s-3191ab599="">{ui.text($.t('admin.accounts.fingerprint.serial'))}</span>}
              </div>
            }
            {$.viewedSnapshot || $.snapshot ? (
              <div
                {...ui.dom({
                  'data-s-3191ab599': '',
                  ref: ctx.attach('resultElement', resultElement),
                  className: 'fingerprint-output',
                })}
              >
                {
                  <ModelFingerprintResult
                    {...ui.props({ 'data-s-3191ab599': '', snapshot: $.viewedSnapshot || $.snapshot })}
                  />
                }
              </div>
            ) : null}
            {$.pollingError ? (
              <p data-s-3191ab599="" className="fingerprint-error" role="status">
                {ui.text($.t('admin.accounts.fingerprint.pollFailed'))}
              </p>
            ) : null}
            {
              <p data-s-3191ab599="" className="fingerprint-note">
                {ui.text($.t('admin.accounts.fingerprint.scope'))}
              </p>
            }
            {$.submitError ? (
              <p data-s-3191ab599="" className="fingerprint-error" role="alert">
                {ui.text($.submitError)}
              </p>
            ) : null}
            {
              <div data-s-3191ab599="" className="fingerprint-history-heading">
                {<strong data-s-3191ab599="">{ui.text($.t('admin.accounts.fingerprint.history'))}</strong>}
                {$.accountId ? (
                  <RouterLink
                    {...ui.props({
                      'data-s-3191ab599': '',
                      to: {
                        path: '/admin/usage/admin',
                        query: {
                          account_id: $.accountId,
                          request_type: 'test',
                        },
                      },
                      onClick: () => {
                        $.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('admin.accounts.fingerprint.usageRecords'))}
                  </RouterLink>
                ) : null}
              </div>
            }
            {$.historyError ? (
              <p data-s-3191ab599="" className="fingerprint-error" role="alert">
                {ui.text($.t('admin.accounts.fingerprint.historyFailed'))}
              </p>
            ) : null}
            {
              <DataTable
                {...ui.props({
                  'data-s-3191ab599': '',
                  columns: $.historyColumns,
                  data: $.history.items,
                  loading: $.loadingHistory,
                  onRowClick: $.viewHistory,
                  slots: {
                    'cell-started_at': ({ row }: any) => ui.text(new Date(row.started_at).toLocaleString()),
                    'cell-source': ({ row }: any) =>
                      ui.text(
                        $.t(
                          `admin.accounts.fingerprint.${row.source === 'scheduled' ? 'scheduled' : 'manual'}`,
                        ),
                      ),
                    'cell-protocol': ({ row }: any) => (
                      <>
                        {ui.text($.protocolLabel(row.resolved_protocol || row.protocol))}
                        {' / '}
                        {ui.text(row.reasoning_effort || $.t('admin.accounts.fingerprint.defaultEffort'))}
                      </>
                    ),
                    'cell-result': ({ row }: any) => (
                      <ModelFingerprintResult
                        {...ui.props({ 'data-s-3191ab599': '', snapshot: row, compact: true })}
                      />
                    ),
                  },
                })}
              />
            }
            {$.history.total > 0 ? (
              <Pagination
                {...ui.props({
                  'data-s-3191ab599': '',
                  page: $.history.page,
                  pageSize: 10,
                  total: $.history.total,
                  showPageSizeSelector: false,
                  onUpdatePage: $.loadHistory,
                })}
              />
            ) : null}
          </div>
        }
      </BaseDialog>
    )
  },
)
