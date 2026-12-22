import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { ref, onMounted, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { opsAPI } from '@/api/admin/ops'
import type { EmailNotificationConfig, AlertSeverity } from '../types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'

import * as ui from '@/ui/view'

export default ui.view('OpsEmailNotificationCard', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const loading = ref(false)
  const config = ref<EmailNotificationConfig | null>(null)

  const showEditor = ref(false)
  const saving = ref(false)
  const draft = ref<EmailNotificationConfig | null>(null)
  const alertRecipientInput = ref('')
  const reportRecipientInput = ref('')
  const alertRecipientError = ref('')
  const reportRecipientError = ref('')

  const severityOptions: Array<{ value: AlertSeverity | ''; label: string }> = [
    { value: '', label: t('admin.ops.email.minSeverityAll') },
    { value: 'critical', label: t('common.critical') },
    { value: 'warning', label: t('common.warning') },
    { value: 'info', label: t('common.info') },
  ]

  async function loadConfig() {
    loading.value = true
    try {
      const data = await opsAPI.getEmailNotificationConfig()
      config.value = data
    } catch (err: any) {
      console.error('[OpsEmailNotificationCard] Failed to load config', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.email.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function saveConfig() {
    if (!draft.value) return
    if (!editorValidation.value.valid) {
      appStore.showError(editorValidation.value.errors[0] || t('admin.ops.email.validation.invalid'))
      return
    }
    saving.value = true
    try {
      config.value = await opsAPI.updateEmailNotificationConfig(draft.value)
      showEditor.value = false
      appStore.showSuccess(t('admin.ops.email.saveSuccess'))
    } catch (err: any) {
      console.error('[OpsEmailNotificationCard] Failed to save config', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.email.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  function openEditor() {
    if (!config.value) return
    draft.value = JSON.parse(JSON.stringify(config.value))
    alertRecipientInput.value = ''
    reportRecipientInput.value = ''
    alertRecipientError.value = ''
    reportRecipientError.value = ''
    showEditor.value = true
  }

  function isValidEmailAddress(email: string): boolean {
    return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)
  }

  function isNonNegativeNumber(value: unknown): boolean {
    return typeof value === 'number' && Number.isFinite(value) && value >= 0
  }

  function validateCronField(enabled: boolean, cron: string): string | null {
    if (!enabled) return null
    if (!cron || !cron.trim()) return t('admin.ops.email.validation.cronRequired')
    if (cron.trim().split(/\s+/).length < 5) return t('admin.ops.email.validation.cronFormat')
    return null
  }

  const editorValidation = computed(() => {
    const errors: string[] = []
    if (!draft.value) return { valid: true, errors }

    if (draft.value.alert.enabled && draft.value.alert.recipients.length === 0) {
      errors.push(t('admin.ops.email.validation.alertRecipientsRequired'))
    }
    if (draft.value.report.enabled && draft.value.report.recipients.length === 0) {
      errors.push(t('admin.ops.email.validation.reportRecipientsRequired'))
    }

    const invalidAlertRecipients = draft.value.alert.recipients.filter((e) => !isValidEmailAddress(e))
    if (invalidAlertRecipients.length > 0) errors.push(t('admin.ops.email.validation.invalidRecipients'))

    const invalidReportRecipients = draft.value.report.recipients.filter((e) => !isValidEmailAddress(e))
    if (invalidReportRecipients.length > 0) errors.push(t('admin.ops.email.validation.invalidRecipients'))

    if (!isNonNegativeNumber(draft.value.alert.rate_limit_per_hour)) {
      errors.push(t('admin.ops.email.validation.rateLimitRange'))
    }
    if (
      !isNonNegativeNumber(draft.value.alert.batching_window_seconds) ||
      draft.value.alert.batching_window_seconds > 86400
    ) {
      errors.push(t('admin.ops.email.validation.batchWindowRange'))
    }

    const dailyErr = validateCronField(
      draft.value.report.daily_summary_enabled,
      draft.value.report.daily_summary_schedule,
    )
    if (dailyErr) errors.push(dailyErr)
    const weeklyErr = validateCronField(
      draft.value.report.weekly_summary_enabled,
      draft.value.report.weekly_summary_schedule,
    )
    if (weeklyErr) errors.push(weeklyErr)
    const digestErr = validateCronField(
      draft.value.report.error_digest_enabled,
      draft.value.report.error_digest_schedule,
    )
    if (digestErr) errors.push(digestErr)
    const accErr = validateCronField(
      draft.value.report.account_health_enabled,
      draft.value.report.account_health_schedule,
    )
    if (accErr) errors.push(accErr)

    if (!isNonNegativeNumber(draft.value.report.error_digest_min_count)) {
      errors.push(t('admin.ops.email.validation.digestMinCountRange'))
    }

    const thr = draft.value.report.account_health_error_rate_threshold
    if (!(typeof thr === 'number' && Number.isFinite(thr) && thr >= 0 && thr <= 100)) {
      errors.push(t('admin.ops.email.validation.accountHealthThresholdRange'))
    }

    return { valid: errors.length === 0, errors }
  })

  function addRecipient(target: 'alert' | 'report') {
    if (!draft.value) return
    const raw = (target === 'alert' ? alertRecipientInput.value : reportRecipientInput.value).trim()
    if (!raw) return

    if (!isValidEmailAddress(raw)) {
      const msg = t('common.invalidEmail')
      if (target === 'alert') alertRecipientError.value = msg
      else reportRecipientError.value = msg
      return
    }

    const normalized = raw.toLowerCase()
    const list = target === 'alert' ? draft.value.alert.recipients : draft.value.report.recipients
    if (!list.includes(normalized)) {
      list.push(normalized)
    }
    if (target === 'alert') alertRecipientInput.value = ''
    else reportRecipientInput.value = ''
    if (target === 'alert') alertRecipientError.value = ''
    else reportRecipientError.value = ''
  }

  function removeRecipient(target: 'alert' | 'report', email: string) {
    if (!draft.value) return
    const list = target === 'alert' ? draft.value.alert.recipients : draft.value.report.recipients
    const idx = list.indexOf(email)
    if (idx >= 0) list.splice(idx, 1)
  }

  onMounted(() => {
    loadConfig()
  })

  const $ = ui.bindings({
    t,
    loading,
    loadConfig,
    config,
    openEditor,
    showEditor,
    saving,
    editorValidation,
    saveConfig,
    draft,
    severityOptions,
    addRecipient,
    alertRecipientInput,
    alertRecipientError,
    removeRecipient,
    reportRecipientInput,
    reportRecipientError,
  })
  return () => (
    <>
      {
        <div className="views-admin-ops-components-ops-email-notification-card__panel card-body">
          {
            <div className="views-admin-ops-components-ops-email-notification-card__panel-2">
              {
                <div>
                  {
                    <h3 className="views-admin-ops-components-ops-email-notification-card__heading">
                      {ui.text($.t('admin.ops.email.title'))}
                    </h3>
                  }
                  {
                    <p className="views-admin-ops-components-ops-email-notification-card__description">
                      {ui.text($.t('admin.ops.email.description'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-email-notification-card__panel-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        className: 'views-admin-ops-components-ops-email-notification-card__action',
                        disabled: $.loading,
                        onClick: $.loadConfig,
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            className: [
                              'views-admin-ops-components-ops-email-notification-card__icon',
                              {
                                'views-admin-ops-components-ops-email-notification-card__icon-2': $.loading,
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
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        size: 'sm',
                        className: '',
                        disabled: !$.config,
                        onClick: $.openEditor,
                      })}
                    >
                      {ui.text($.t('common.edit'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
          {!$.config ? (
            <div className="views-admin-ops-components-ops-email-notification-card__panel-4">
              {$.loading ? (
                <span>{ui.text($.t('admin.ops.email.loading'))}</span>
              ) : (
                <span>{ui.text($.t('admin.ops.email.noData'))}</span>
              )}
            </div>
          ) : (
            <div className="views-admin-ops-components-ops-email-notification-card__panel-5">
              {
                <div className="views-admin-ops-components-ops-email-notification-card__panel-6">
                  {
                    <h4 className="views-admin-ops-components-ops-email-notification-card__heading-2">
                      {ui.text($.t('admin.ops.email.alertTitle'))}
                    </h4>
                  }
                  {
                    <div className="views-admin-ops-components-ops-email-notification-card__panel-7">
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('common.enabled'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text(
                                $.config.alert.enabled ? $.t('common.enabled') : $.t('common.disabled'),
                              )}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('admin.ops.email.recipients'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text($.config.alert.recipients.length)}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('admin.ops.email.minSeverity'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text($.config.alert.min_severity || $.t('admin.ops.email.minSeverityAll'))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('admin.ops.email.rateLimitPerHour'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text($.config.alert.rate_limit_per_hour)}
                            </span>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-email-notification-card__panel-6">
                  {
                    <h4 className="views-admin-ops-components-ops-email-notification-card__heading-2">
                      {ui.text($.t('admin.ops.email.reportTitle'))}
                    </h4>
                  }
                  {
                    <div className="views-admin-ops-components-ops-email-notification-card__panel-7">
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('common.enabled'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text(
                                $.config.report.enabled ? $.t('common.enabled') : $.t('common.disabled'),
                              )}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-8">
                          {ui.text($.t('admin.ops.email.recipients'))}
                          {': '}
                          {
                            <span className="views-admin-ops-components-ops-email-notification-card__text">
                              {ui.text($.config.report.recipients.length)}
                            </span>
                          }
                        </div>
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
            show: $.showEditor,
            title: $.t('admin.ops.email.title'),
            width: 'extra-wide',
            onClose: () => {
              $.showEditor = false
            },
            slots: {
              footer: () => (
                <div className="views-admin-ops-components-ops-email-notification-card__panel-17">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: '',
                        onClick: () => {
                          $.showEditor = false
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
                        disabled: $.saving || !$.editorValidation.valid,
                        onClick: $.saveConfig,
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
          {$.draft ? (
            <div className="views-admin-ops-components-ops-email-notification-card__panel-5">
              {!$.editorValidation.valid ? (
                <div className="views-admin-ops-components-ops-email-notification-card__panel-9">
                  {
                    <div className="views-admin-ops-components-ops-email-notification-card__panel-10">
                      {ui.text($.t('admin.ops.email.validation.title'))}
                    </div>
                  }
                  {
                    <ul className="views-admin-ops-components-ops-email-notification-card__list">
                      {ui.list($.editorValidation.errors, (msg) => (
                        <li key={msg}>{ui.text(msg)}</li>
                      ))}
                    </ul>
                  }
                </div>
              ) : null}
              {
                <div className="views-admin-ops-components-ops-email-notification-card__panel-6">
                  {
                    <h4 className="views-admin-ops-components-ops-email-notification-card__heading-3">
                      {ui.text($.t('admin.ops.email.alertTitle'))}
                    </h4>
                  }
                  {
                    <div className="views-admin-ops-components-ops-email-notification-card__panel-11">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('common.enabled'))}
                            </div>
                          }
                          {
                            <label className="views-admin-ops-components-ops-email-notification-card__label">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      type: 'checkbox',
                                      className:
                                        'views-admin-ops-components-ops-email-notification-card__field',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.draft.alert.enabled,
                                      ($next: any) => {
                                        $.draft!.alert.enabled = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span>
                                  {ui.text(
                                    $.draft.alert.enabled ? $.t('common.enabled') : $.t('common.disabled'),
                                  )}
                                </span>
                              }
                            </label>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.minSeverity'))}
                            </div>
                          }
                          {
                            <Select
                              {...ui.props({
                                options: $.severityOptions,
                                modelValue: $.draft.alert.min_severity,
                                onUpdateModelValue: ($next: any) => {
                                  $.draft!.alert.min_severity = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-13">
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.recipients'))}
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-14">
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'email',
                                      className: 'input',
                                      placeholder: $.t('admin.ops.email.recipients'),
                                      onKeyDown: ui.event(['enter', 'prevent'], () => {
                                        $.addRecipient('alert')
                                      }),
                                    },
                                    ui.control(
                                      'input',
                                      'email',
                                      $.alertRecipientInput,
                                      ($next: any) => {
                                        $.alertRecipientInput = $next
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
                                    className:
                                      'views-admin-ops-components-ops-email-notification-card__action-2',
                                    type: 'button',
                                    onClick: () => {
                                      $.addRecipient('alert')
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.add'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {$.alertRecipientError ? (
                            <p className="views-admin-ops-components-ops-email-notification-card__description-2">
                              {ui.text($.alertRecipientError)}
                            </p>
                          ) : null}
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-15">
                              {ui.list($.draft.alert.recipients, (email) => (
                                <span
                                  key={email}
                                  className="views-admin-ops-components-ops-email-notification-card__text-2"
                                >
                                  {ui.text(email)}{' '}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        type: 'button',
                                        className:
                                          'views-admin-ops-components-ops-email-notification-card__action-3',
                                        onClick: () => {
                                          $.removeRecipient('alert', email)
                                        },
                                      })}
                                    >
                                      {' × '}
                                    </LiquidButton>
                                  }
                                </span>
                              ))}
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__description">
                              {ui.text($.t('admin.ops.email.recipientsHint'))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.rateLimitPerHour'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                { type: 'number', min: '0', max: '100000', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draft.alert.rate_limit_per_hour,
                                  ($next: any) => {
                                    $.draft!.alert.rate_limit_per_hour = $next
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
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.batchWindowSeconds'))}
                            </div>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                { type: 'number', min: '0', max: '86400', className: 'input' },
                                ui.control(
                                  'input',
                                  'number',
                                  $.draft.alert.batching_window_seconds,
                                  ($next: any) => {
                                    $.draft!.alert.batching_window_seconds = $next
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
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.includeResolved'))}
                            </div>
                          }
                          {
                            <label className="views-admin-ops-components-ops-email-notification-card__label">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      type: 'checkbox',
                                      className:
                                        'views-admin-ops-components-ops-email-notification-card__field',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.draft.alert.include_resolved_alerts,
                                      ($next: any) => {
                                        $.draft!.alert.include_resolved_alerts = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span>
                                  {ui.text(
                                    $.draft.alert.include_resolved_alerts
                                      ? $.t('common.enabled')
                                      : $.t('common.disabled'),
                                  )}
                                </span>
                              }
                            </label>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="views-admin-ops-components-ops-email-notification-card__panel-6">
                  {
                    <h4 className="views-admin-ops-components-ops-email-notification-card__heading-3">
                      {ui.text($.t('admin.ops.email.reportTitle'))}
                    </h4>
                  }
                  {
                    <div className="views-admin-ops-components-ops-email-notification-card__panel-11">
                      {
                        <div>
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('common.enabled'))}
                            </div>
                          }
                          {
                            <label className="views-admin-ops-components-ops-email-notification-card__label">
                              {
                                <LiquidCheckboxField
                                  {...ui.props(
                                    {
                                      type: 'checkbox',
                                      className:
                                        'views-admin-ops-components-ops-email-notification-card__field',
                                    },
                                    ui.control(
                                      'input',
                                      'checkbox',
                                      $.draft.report.enabled,
                                      ($next: any) => {
                                        $.draft!.report.enabled = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span>
                                  {ui.text(
                                    $.draft.report.enabled ? $.t('common.enabled') : $.t('common.disabled'),
                                  )}
                                </span>
                              }
                            </label>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-13">
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                              {ui.text($.t('admin.ops.email.recipients'))}
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-14">
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      type: 'email',
                                      className: 'input',
                                      placeholder: $.t('admin.ops.email.recipients'),
                                      onKeyDown: ui.event(['enter', 'prevent'], () => {
                                        $.addRecipient('report')
                                      }),
                                    },
                                    ui.control(
                                      'input',
                                      'email',
                                      $.reportRecipientInput,
                                      ($next: any) => {
                                        $.reportRecipientInput = $next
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
                                    className:
                                      'views-admin-ops-components-ops-email-notification-card__action-2',
                                    type: 'button',
                                    onClick: () => {
                                      $.addRecipient('report')
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.add'))}
                                </LiquidButton>
                              }
                            </div>
                          }
                          {$.reportRecipientError ? (
                            <p className="views-admin-ops-components-ops-email-notification-card__description-2">
                              {ui.text($.reportRecipientError)}
                            </p>
                          ) : null}
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-15">
                              {ui.list($.draft.report.recipients, (email) => (
                                <span
                                  key={email}
                                  className="views-admin-ops-components-ops-email-notification-card__text-2"
                                >
                                  {ui.text(email)}{' '}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        type: 'button',
                                        className:
                                          'views-admin-ops-components-ops-email-notification-card__action-3',
                                        onClick: () => {
                                          $.removeRecipient('report', email)
                                        },
                                      })}
                                    >
                                      {' × '}
                                    </LiquidButton>
                                  }
                                </span>
                              ))}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div className="views-admin-ops-components-ops-email-notification-card__panel-13">
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-11">
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.dailySummary'))}
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-3">
                                      {
                                        <label className="views-admin-ops-components-ops-email-notification-card__label">
                                          {
                                            <LiquidCheckboxField
                                              {...ui.props(
                                                {
                                                  type: 'checkbox',
                                                  className:
                                                    'views-admin-ops-components-ops-email-notification-card__field',
                                                },
                                                ui.control(
                                                  'input',
                                                  'checkbox',
                                                  $.draft.report.daily_summary_enabled,
                                                  ($next: any) => {
                                                    $.draft!.report.daily_summary_enabled = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.ops.email.cronPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.draft.report.daily_summary_schedule,
                                              ($next: any) => {
                                                $.draft!.report.daily_summary_schedule = $next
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
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.weeklySummary'))}
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-3">
                                      {
                                        <label className="views-admin-ops-components-ops-email-notification-card__label">
                                          {
                                            <LiquidCheckboxField
                                              {...ui.props(
                                                {
                                                  type: 'checkbox',
                                                  className:
                                                    'views-admin-ops-components-ops-email-notification-card__field',
                                                },
                                                ui.control(
                                                  'input',
                                                  'checkbox',
                                                  $.draft.report.weekly_summary_enabled,
                                                  ($next: any) => {
                                                    $.draft!.report.weekly_summary_enabled = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.ops.email.cronPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.draft.report.weekly_summary_schedule,
                                              ($next: any) => {
                                                $.draft!.report.weekly_summary_schedule = $next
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
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.errorDigest'))}
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-3">
                                      {
                                        <label className="views-admin-ops-components-ops-email-notification-card__label">
                                          {
                                            <LiquidCheckboxField
                                              {...ui.props(
                                                {
                                                  type: 'checkbox',
                                                  className:
                                                    'views-admin-ops-components-ops-email-notification-card__field',
                                                },
                                                ui.control(
                                                  'input',
                                                  'checkbox',
                                                  $.draft.report.error_digest_enabled,
                                                  ($next: any) => {
                                                    $.draft!.report.error_digest_enabled = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.ops.email.cronPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.draft.report.error_digest_schedule,
                                              ($next: any) => {
                                                $.draft!.report.error_digest_schedule = $next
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
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.errorDigestMinCount'))}
                                    </div>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        { type: 'number', min: '0', max: '1000000', className: 'input' },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.draft.report.error_digest_min_count,
                                          ($next: any) => {
                                            $.draft!.report.error_digest_min_count = $next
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
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.accountHealth'))}
                                    </div>
                                  }
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-3">
                                      {
                                        <label className="views-admin-ops-components-ops-email-notification-card__label">
                                          {
                                            <LiquidCheckboxField
                                              {...ui.props(
                                                {
                                                  type: 'checkbox',
                                                  className:
                                                    'views-admin-ops-components-ops-email-notification-card__field',
                                                },
                                                ui.control(
                                                  'input',
                                                  'checkbox',
                                                  $.draft.report.account_health_enabled,
                                                  ($next: any) => {
                                                    $.draft!.report.account_health_enabled = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.ops.email.cronPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.draft.report.account_health_schedule,
                                              ($next: any) => {
                                                $.draft!.report.account_health_schedule = $next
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
                              {
                                <div>
                                  {
                                    <div className="views-admin-ops-components-ops-email-notification-card__panel-12">
                                      {ui.text($.t('admin.ops.email.accountHealthThreshold'))}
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
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.draft.report.account_health_error_rate_threshold,
                                          ($next: any) => {
                                            $.draft!.report.account_health_error_rate_threshold = $next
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
                          {
                            <div className="views-admin-ops-components-ops-email-notification-card__panel-16">
                              {ui.text($.t('admin.ops.email.reportHint'))}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          ) : null}
        </BaseDialog>
      }
    </>
  )
})
