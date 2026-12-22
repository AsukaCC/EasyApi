import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { opsAPI } from '@/api/admin/ops'
import type { OpsAlertRuntimeSettings } from '../types'
import BaseDialog from '@/components/common/BaseDialog'

import * as ui from '@/ui/view'

export default ui.view('OpsRuntimeSettingsCard', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const loading = ref(false)
  const saving = ref(false)

  const alertSettings = ref<OpsAlertRuntimeSettings | null>(null)

  const showAlertEditor = ref(false)
  const draftAlert = ref<OpsAlertRuntimeSettings | null>(null)

  type ValidationResult = { valid: boolean; errors: string[] }

  function normalizeSeverities(input: Array<string | null | undefined> | null | undefined): string[] {
    if (!input || input.length === 0) return []
    const allowed = new Set(['P0', 'P1', 'P2', 'P3'])
    const out: string[] = []
    const seen = new Set<string>()
    for (const raw of input) {
      const s = String(raw || '')
        .trim()
        .toUpperCase()
      if (!s) continue
      if (!allowed.has(s)) continue
      if (seen.has(s)) continue
      seen.add(s)
      out.push(s)
    }
    return out
  }

  function validateRuntimeSettings(settings: OpsAlertRuntimeSettings): ValidationResult {
    const errors: string[] = []

    const evalSeconds = settings.evaluation_interval_seconds
    if (!Number.isFinite(evalSeconds) || evalSeconds < 1 || evalSeconds > 86400) {
      errors.push(t('admin.ops.runtime.validation.evalIntervalRange'))
    }

    // Thresholds validation
    const thresholds = settings.thresholds
    if (thresholds) {
      if (thresholds.sla_percent_min != null) {
        if (
          !Number.isFinite(thresholds.sla_percent_min) ||
          thresholds.sla_percent_min < 0 ||
          thresholds.sla_percent_min > 100
        ) {
          errors.push(t('admin.ops.runtime.validation.slaMinPercentRange'))
        }
      }
      if (thresholds.ttft_p99_ms_max != null) {
        if (!Number.isFinite(thresholds.ttft_p99_ms_max) || thresholds.ttft_p99_ms_max < 0) {
          errors.push(t('admin.ops.runtime.validation.ttftP99MaxRange'))
        }
      }
      if (thresholds.request_error_rate_percent_max != null) {
        if (
          !Number.isFinite(thresholds.request_error_rate_percent_max) ||
          thresholds.request_error_rate_percent_max < 0 ||
          thresholds.request_error_rate_percent_max > 100
        ) {
          errors.push(t('admin.ops.runtime.validation.requestErrorRateMaxRange'))
        }
      }
      if (thresholds.upstream_error_rate_percent_max != null) {
        if (
          !Number.isFinite(thresholds.upstream_error_rate_percent_max) ||
          thresholds.upstream_error_rate_percent_max < 0 ||
          thresholds.upstream_error_rate_percent_max > 100
        ) {
          errors.push(t('admin.ops.runtime.validation.upstreamErrorRateMaxRange'))
        }
      }
    }

    const lock = settings.distributed_lock
    if (lock?.enabled) {
      if (!lock.key || lock.key.trim().length < 3) {
        errors.push(t('admin.ops.runtime.validation.lockKeyRequired'))
      } else if (!lock.key.startsWith('ops:')) {
        errors.push(t('admin.ops.runtime.validation.lockKeyPrefix', { prefix: 'ops:' }))
      }
      if (!Number.isFinite(lock.ttl_seconds) || lock.ttl_seconds < 1 || lock.ttl_seconds > 86400) {
        errors.push(t('admin.ops.runtime.validation.lockTtlRange'))
      }
    }

    // Silencing validation (alert-only)
    const silencing = settings.silencing
    if (silencing?.enabled) {
      const until = (silencing.global_until_rfc3339 || '').trim()
      if (until) {
        const parsed = Date.parse(until)
        if (!Number.isFinite(parsed)) errors.push(t('admin.ops.runtime.silencing.validation.timeFormat'))
      }

      const entries = Array.isArray(silencing.entries) ? silencing.entries : []
      for (let idx = 0; idx < entries.length; idx++) {
        const entry = entries[idx]
        const untilEntry = (entry?.until_rfc3339 || '').trim()
        if (!untilEntry) {
          errors.push(t('admin.ops.runtime.silencing.entries.validation.untilRequired'))
          break
        }
        const parsedEntry = Date.parse(untilEntry)
        if (!Number.isFinite(parsedEntry)) {
          errors.push(t('admin.ops.runtime.silencing.entries.validation.untilFormat'))
          break
        }
        const ruleId = (entry as any)?.rule_id
        if (ruleId != null && (typeof ruleId !== 'string' || !ruleId.trim())) {
          errors.push(t('admin.ops.runtime.silencing.entries.validation.ruleIdPositive'))
          break
        }
        if ((entry as any)?.severities) {
          const raw = (entry as any).severities
          const normalized = normalizeSeverities(Array.isArray(raw) ? raw : [raw])
          if (Array.isArray(raw) && raw.length > 0 && normalized.length === 0) {
            errors.push(t('admin.ops.runtime.silencing.entries.validation.severitiesFormat'))
            break
          }
        }
      }
    }

    return { valid: errors.length === 0, errors }
  }

  const alertValidation = computed(() => {
    if (!draftAlert.value) return { valid: true, errors: [] as string[] }
    return validateRuntimeSettings(draftAlert.value)
  })

  async function loadSettings() {
    loading.value = true
    try {
      alertSettings.value = await opsAPI.getAlertRuntimeSettings()
    } catch (err: any) {
      console.error('[OpsRuntimeSettingsCard] Failed to load runtime settings', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.runtime.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  function openAlertEditor() {
    if (!alertSettings.value) return
    draftAlert.value = JSON.parse(JSON.stringify(alertSettings.value))

    // Backwards-compat: ensure nested settings exist even if API payload is older.
    if (draftAlert.value) {
      if (!draftAlert.value.distributed_lock) {
        draftAlert.value.distributed_lock = {
          enabled: true,
          key: 'ops:alert:evaluator:leader',
          ttl_seconds: 30,
        }
      }
      if (!draftAlert.value.silencing) {
        draftAlert.value.silencing = {
          enabled: false,
          global_until_rfc3339: '',
          global_reason: '',
          entries: [],
        }
      }
      if (!Array.isArray(draftAlert.value.silencing.entries)) {
        draftAlert.value.silencing.entries = []
      }
      if (!draftAlert.value.thresholds) {
        draftAlert.value.thresholds = {
          sla_percent_min: 99.5,
          ttft_p99_ms_max: 500,
          request_error_rate_percent_max: 5,
          upstream_error_rate_percent_max: 5,
        }
      }
    }

    showAlertEditor.value = true
  }

  function addSilenceEntry() {
    if (!draftAlert.value) return
    if (!draftAlert.value.silencing) {
      draftAlert.value.silencing = { enabled: true, global_until_rfc3339: '', global_reason: '', entries: [] }
    }
    if (!Array.isArray(draftAlert.value.silencing.entries)) {
      draftAlert.value.silencing.entries = []
    }
    draftAlert.value.silencing.entries.push({
      rule_id: undefined,
      severities: [],
      until_rfc3339: '',
      reason: '',
    })
  }

  function removeSilenceEntry(index: number) {
    if (!draftAlert.value?.silencing?.entries) return
    draftAlert.value.silencing.entries.splice(index, 1)
  }

  function updateSilenceEntryRuleId(index: number, raw: string) {
    const entries = draftAlert.value?.silencing?.entries
    if (!entries || !entries[index]) return
    const trimmed = raw.trim()
    if (!trimmed) {
      delete (entries[index] as any).rule_id
      return
    }
    ;(entries[index] as any).rule_id = trimmed
  }

  function updateSilenceEntrySeverities(index: number, raw: string) {
    const entries = draftAlert.value?.silencing?.entries
    if (!entries || !entries[index]) return
    const parts = raw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
    ;(entries[index] as any).severities = normalizeSeverities(parts)
  }

  async function saveAlertSettings() {
    if (!draftAlert.value) return
    if (!alertValidation.value.valid) {
      appStore.showError(alertValidation.value.errors[0] || t('admin.ops.runtime.validation.invalid'))
      return
    }

    saving.value = true
    try {
      alertSettings.value = await opsAPI.updateAlertRuntimeSettings(draftAlert.value)
      showAlertEditor.value = false
      appStore.showSuccess(t('admin.ops.runtime.saveSuccess'))
    } catch (err: any) {
      console.error('[OpsRuntimeSettingsCard] Failed to save alert runtime settings', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.runtime.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(() => {
    loadSettings()
  })

  const $ = ui.bindings({
    t,
    loading,
    loadSettings,
    alertSettings,
    openAlertEditor,
    showAlertEditor,
    saving,
    alertValidation,
    saveAlertSettings,
    draftAlert,
    addSilenceEntry,
    removeSilenceEntry,
    updateSilenceEntryRuleId,
    updateSilenceEntrySeverities,
  })
  return () => (
    <>
      {
        <div className="views-admin-ops-components-ops-runtime-settings-card__panel card-body">
          {
            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-2">
              {
                <div>
                  {
                    <h3 className="views-admin-ops-components-ops-runtime-settings-card__heading">
                      {ui.text($.t('admin.ops.runtime.title'))}
                    </h3>
                  }
                  {
                    <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                      {ui.text($.t('admin.ops.runtime.description'))}
                    </p>
                  }
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    className: 'views-admin-ops-components-ops-runtime-settings-card__action',
                    disabled: $.loading,
                    onClick: $.loadSettings,
                  })}
                >
                  {
                    <svg
                      {...ui.dom({
                        className: [
                          'views-admin-ops-components-ops-runtime-settings-card__icon',
                          {
                            'views-admin-ops-components-ops-runtime-settings-card__icon-2': $.loading,
                          },
                        ],
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                      })}
                    >
                      {
                        <path
                          {...ui.dom({
                            strokeLinecap: 'round',
                            strokeLinejoin: 'round',
                            strokeWidth: '2',
                            d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                          })}
                        />
                      }
                    </svg>
                  }{' '}
                  {ui.text($.t('common.refresh'))}
                </LiquidButton>
              }
            </div>
          }
          {!$.alertSettings ? (
            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-3">
              {$.loading ? (
                <span>{ui.text($.t('admin.ops.runtime.loading'))}</span>
              ) : (
                <span>{ui.text($.t('admin.ops.runtime.noData'))}</span>
              )}
            </div>
          ) : (
            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-4">
              {
                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-5">
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-6">
                      {
                        <h4 className="views-admin-ops-components-ops-runtime-settings-card__heading-2">
                          {ui.text($.t('admin.ops.runtime.alertTitle'))}
                        </h4>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            size: 'sm',
                            className: '',
                            onClick: $.openAlertEditor,
                          })}
                        >
                          {ui.text($.t('common.edit'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-7">
                      {
                        <div className="views-admin-ops-components-ops-runtime-settings-card__panel-8">
                          {ui.text($.t('admin.ops.runtime.evalIntervalSeconds'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-runtime-settings-card__text">
                              {ui.text($.alertSettings.evaluation_interval_seconds)}
                              {'s'}
                            </span>
                          }
                        </div>
                      }
                      {$.alertSettings.silencing?.enabled &&
                      $.alertSettings.silencing.global_until_rfc3339 ? (
                        <div className="views-admin-ops-components-ops-runtime-settings-card__panel-9">
                          {ui.text($.t('admin.ops.runtime.silencing.globalUntil'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-runtime-settings-card__text-2">
                              {ui.text($.alertSettings.silencing.global_until_rfc3339)}
                            </span>
                          }
                        </div>
                      ) : null}
                      {
                        <details className="views-admin-ops-components-ops-runtime-settings-card__details">
                          {
                            <summary className="views-admin-ops-components-ops-runtime-settings-card__summary">
                              {ui.text($.t('admin.ops.runtime.showAdvancedDeveloperSettings'))}
                            </summary>
                          }
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-10">
                              {
                                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-11">
                                  {ui.text($.t('admin.ops.runtime.lockEnabled'))}
                                  {': '}
                                  {
                                    <span className="views-admin-ops-components-ops-runtime-settings-card__text-3">
                                      {ui.text($.alertSettings.distributed_lock.enabled)}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-11">
                                  {ui.text($.t('admin.ops.runtime.lockKey'))}
                                  {': '}
                                  {
                                    <span className="views-admin-ops-components-ops-runtime-settings-card__text-3">
                                      {ui.text($.alertSettings.distributed_lock.key)}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-11">
                                  {ui.text($.t('admin.ops.runtime.lockTTLSeconds'))}
                                  {': '}
                                  {
                                    <span className="views-admin-ops-components-ops-runtime-settings-card__text-3">
                                      {ui.text($.alertSettings.distributed_lock.ttl_seconds)}
                                      {'s'}
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </details>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          )}
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showAlertEditor,
            title: $.t('admin.ops.runtime.alertTitle'),
            width: 'extra-wide',
            onClose: () => {
              $.showAlertEditor = false
            },
            slots: {
              footer: () => (
                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-27">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: '',
                        onClick: () => {
                          $.showAlertEditor = false
                        },
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        className: '',
                        disabled: $.saving || !$.alertValidation.valid,
                        onClick: $.saveAlertSettings,
                      })}
                    >
                      {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {$.draftAlert ? (
            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-12">
              {!$.alertValidation.valid ? (
                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-13">
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-14">
                      {ui.text($.t('admin.ops.runtime.validation.title'))}
                    </div>
                  }
                  {
                    <ul className="views-admin-ops-components-ops-runtime-settings-card__list">
                      {ui.list($.alertValidation.errors, (msg) => (
                        <li key={msg}>{ui.text(msg)}</li>
                      ))}
                    </ul>
                  }
                </div>
              ) : null}
              {
                <div>
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                      {ui.text($.t('admin.ops.runtime.evalIntervalSeconds'))}
                    </div>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          type: 'number',
                          min: '1',
                          max: '86400',
                          className: 'input',
                          'aria-invalid': !$.alertValidation.valid,
                        },
                        ui.control(
                          'input',
                          'number',
                          $.draftAlert.evaluation_interval_seconds,
                          ($next: any) => {
                            $.draftAlert!.evaluation_interval_seconds = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p className="views-admin-ops-components-ops-runtime-settings-card__description-2">
                      {ui.text($.t('admin.ops.runtime.evalIntervalHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-5">
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-16">
                      {ui.text($.t('admin.ops.settings.metricThresholds'))}
                    </div>
                  }
                  {
                    <p className="views-admin-ops-components-ops-runtime-settings-card__description-3">
                      {ui.text($.t('admin.ops.settings.metricThresholdsHint'))}
                    </p>
                  }
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-17">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.settings.slaMinPercent'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '0',
                                  max: '100',
                                  step: '0.1',
                                  className: 'input',
                                  placeholder: '99.5',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draftAlert.thresholds.sla_percent_min,
                                  ($next: any) => {
                                    $.draftAlert!.thresholds.sla_percent_min = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                              {ui.text($.t('admin.ops.settings.slaMinPercentHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.settings.ttftP99MaxMs'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '0',
                                  step: '100',
                                  className: 'input',
                                  placeholder: '500',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draftAlert.thresholds.ttft_p99_ms_max,
                                  ($next: any) => {
                                    $.draftAlert!.thresholds.ttft_p99_ms_max = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                              {ui.text($.t('admin.ops.settings.ttftP99MaxMsHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.settings.requestErrorRateMaxPercent'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '0',
                                  max: '100',
                                  step: '0.1',
                                  className: 'input',
                                  placeholder: '5',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draftAlert.thresholds.request_error_rate_percent_max,
                                  ($next: any) => {
                                    $.draftAlert!.thresholds.request_error_rate_percent_max = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                              {ui.text($.t('admin.ops.settings.requestErrorRateMaxPercentHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.settings.upstreamErrorRateMaxPercent'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '0',
                                  max: '100',
                                  step: '0.1',
                                  className: 'input',
                                  placeholder: '5',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draftAlert.thresholds.upstream_error_rate_percent_max,
                                  ($next: any) => {
                                    $.draftAlert!.thresholds.upstream_error_rate_percent_max = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                              {ui.text($.t('admin.ops.settings.upstreamErrorRateMaxPercentHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-runtime-settings-card__panel-5">
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-16">
                      {ui.text($.t('admin.ops.runtime.silencing.title'))}
                    </div>
                  }
                  {
                    <label className="views-admin-ops-components-ops-runtime-settings-card__label">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            {
                              type: 'checkbox',
                              className: 'views-admin-ops-components-ops-runtime-settings-card__field',
                            },
                            ui.control(
                              'input',
                              'checkbox',
                              $.draftAlert.silencing.enabled,
                              ($next: any) => {
                                $.draftAlert!.silencing.enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span>{ui.text($.t('admin.ops.runtime.silencing.enabled'))}</span>}
                    </label>
                  }
                  {$.draftAlert.silencing.enabled ? (
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-18">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.runtime.silencing.globalUntil'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'text',
                                  className:
                                    'views-admin-ops-components-ops-runtime-settings-card__field-2 input',
                                  placeholder: '2026-01-05T00:00:00Z',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.draftAlert.silencing.global_until_rfc3339,
                                  ($next: any) => {
                                    $.draftAlert!.silencing.global_until_rfc3339 = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description">
                              {ui.text($.t('admin.ops.runtime.silencing.untilHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                              {ui.text($.t('admin.ops.runtime.silencing.reason'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'text',
                                  className: 'input',
                                  placeholder: $.t('admin.ops.runtime.silencing.reasonPlaceholder'),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.draftAlert.silencing.global_reason,
                                  ($next: any) => {
                                    $.draftAlert!.silencing.global_reason = $next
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
                        <div className="views-admin-ops-components-ops-runtime-settings-card__panel-19">
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-20">
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-21">
                                      {ui.text($.t('admin.ops.runtime.silencing.entries.title'))}
                                    </div>
                                  }
                                  {
                                    <p className="views-admin-ops-components-ops-runtime-settings-card__description-4">
                                      {ui.text($.t('admin.ops.runtime.silencing.entries.hint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'outline',
                                    size: 'sm',
                                    className: '',
                                    type: 'button',
                                    onClick: $.addSilenceEntry,
                                  })}
                                >
                                  {ui.text($.t('admin.ops.runtime.silencing.entries.add'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {!$.draftAlert.silencing.entries?.length ? (
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-22">
                              {ui.text($.t('admin.ops.runtime.silencing.entries.empty'))}
                            </div>
                          ) : (
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-18">
                              {ui.list($.draftAlert.silencing.entries, (entry, idx) => (
                                <div
                                  key={idx}
                                  className="views-admin-ops-components-ops-runtime-settings-card__panel-23"
                                >
                                  {
                                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-6">
                                      {
                                        <div className="views-admin-ops-components-ops-runtime-settings-card__panel-21">
                                          {ui.text(
                                            $.t('admin.ops.runtime.silencing.entries.entryTitle', {
                                              n: idx + 1,
                                            }),
                                          )}
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            variant: 'destructive',
                                            size: 'sm',
                                            className: '',
                                            type: 'button',
                                            onClick: () => {
                                              $.removeSilenceEntry(idx)
                                            },
                                          })}
                                        >
                                          {ui.text($.t('common.delete'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-7">
                                      {
                                        <div>
                                          {
                                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                                              {ui.text($.t('admin.ops.runtime.silencing.entries.ruleId'))}
                                            </div>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom({
                                                value:
                                                  typeof (entry as any).rule_id === 'string'
                                                    ? (entry as any).rule_id
                                                    : '',
                                                type: 'text',
                                                className:
                                                  'views-admin-ops-components-ops-runtime-settings-card__field-2 input',
                                                placeholder: $.t(
                                                  'admin.ops.runtime.silencing.entries.ruleIdPlaceholder',
                                                ),
                                                onInput: ($event: any) => {
                                                  $.updateSilenceEntryRuleId(
                                                    idx,
                                                    ($event.target as HTMLInputElement).value,
                                                  )
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div>
                                          {
                                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                                              {ui.text($.t('admin.ops.runtime.silencing.entries.severities'))}
                                            </div>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom({
                                                value: Array.isArray((entry as any).severities)
                                                  ? (entry as any).severities.join(', ')
                                                  : '',
                                                type: 'text',
                                                className:
                                                  'views-admin-ops-components-ops-runtime-settings-card__field-2 input',
                                                placeholder: $.t(
                                                  'admin.ops.runtime.silencing.entries.severitiesPlaceholder',
                                                ),
                                                onInput: ($event: any) => {
                                                  $.updateSilenceEntrySeverities(
                                                    idx,
                                                    ($event.target as HTMLInputElement).value,
                                                  )
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div>
                                          {
                                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                                              {ui.text($.t('admin.ops.runtime.silencing.entries.until'))}
                                            </div>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  type: 'text',
                                                  className:
                                                    'views-admin-ops-components-ops-runtime-settings-card__field-2 input',
                                                  placeholder: '2026-01-05T00:00:00Z',
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  (entry as any).until_rfc3339,
                                                  ($next: any) => {
                                                    ;(entry as any).until_rfc3339 = $next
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
                                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-15">
                                              {ui.text($.t('admin.ops.runtime.silencing.entries.reason'))}
                                            </div>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  type: 'text',
                                                  className: 'input',
                                                  placeholder: $.t(
                                                    'admin.ops.runtime.silencing.reasonPlaceholder',
                                                  ),
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  (entry as any).reason,
                                                  ($next: any) => {
                                                    ;(entry as any).reason = $next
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
                          )}
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {
                <details className="views-admin-ops-components-ops-runtime-settings-card__details-2">
                  {
                    <summary className="views-admin-ops-components-ops-runtime-settings-card__summary-2">
                      {ui.text($.t('admin.ops.runtime.advancedSettingsSummary'))}
                    </summary>
                  }
                  {
                    <div className="views-admin-ops-components-ops-runtime-settings-card__panel-24">
                      {
                        <div>
                          {
                            <label className="views-admin-ops-components-ops-runtime-settings-card__label-2">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      type: 'checkbox',
                                      className:
                                        'views-admin-ops-components-ops-runtime-settings-card__field',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.draftAlert.distributed_lock.enabled,
                                      ($next: any) => {
                                        $.draftAlert!.distributed_lock.enabled = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {<span>{ui.text($.t('admin.ops.runtime.lockEnabled'))}</span>}
                            </label>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-runtime-settings-card__panel-25">
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-26">
                              {ui.text($.t('admin.ops.runtime.lockKey'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'text',
                                  className:
                                    'views-admin-ops-components-ops-runtime-settings-card__field-3 input',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.draftAlert.distributed_lock.key,
                                  ($next: any) => {
                                    $.draftAlert!.distributed_lock.key = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {$.draftAlert.distributed_lock.enabled ? (
                            <p className="views-admin-ops-components-ops-runtime-settings-card__description-5">
                              {ui.text(
                                $.t('admin.ops.runtime.validation.lockKeyHint', {
                                  prefix: 'ops:',
                                }),
                              )}
                            </p>
                          ) : null}
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-runtime-settings-card__panel-26">
                              {ui.text($.t('admin.ops.runtime.lockTTLSeconds'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  type: 'number',
                                  min: '1',
                                  max: '86400',
                                  className:
                                    'views-admin-ops-components-ops-runtime-settings-card__field-3 input',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draftAlert.distributed_lock.ttl_seconds,
                                  ($next: any) => {
                                    $.draftAlert!.distributed_lock.ttl_seconds = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                </details>
              }
            </div>
          ) : null}
        </BaseDialog>
      }
    </>
  )
})
