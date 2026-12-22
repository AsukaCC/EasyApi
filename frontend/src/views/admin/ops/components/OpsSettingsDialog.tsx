import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, computed, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { opsAPI } from '@/api/admin/ops'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import type {
  OpsAlertRuntimeSettings,
  EmailNotificationConfig,
  AlertSeverity,
  OpsAdvancedSettings,
  OpsMetricThresholds,
} from '../types'
import './OpsSettingsDialog.css'

import * as ui from '@/ui/view'

export default ui.view('OpsSettingsDialog', ['show'], ['onClose', 'onSaved'], ['show'], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const props = ctx.inputs<{
    show: boolean
  }>()

  const emit = ctx.events<{
    close: []
    saved: []
  }>()

  const loading = ref(false)
  const settingsLoaded = ref(false)
  const saving = ref(false)
  const sections = ['dataCollection', 'notifications', 'metricThresholds', 'advancedSettings'] as const
  const section = ref<(typeof sections)[number]>('dataCollection')

  // 运行时设置
  const runtimeSettings = ref<OpsAlertRuntimeSettings | null>(null)
  // 邮件通知配置
  const emailConfig = ref<EmailNotificationConfig | null>(null)
  // 高级设置
  const advancedSettings = ref<OpsAdvancedSettings | null>(null)
  // 指标阈值配置
  const metricThresholds = ref<OpsMetricThresholds>({
    sla_percent_min: 99.5,
    ttft_p99_ms_max: 500,
    request_error_rate_percent_max: 5,
    upstream_error_rate_percent_max: 5,
  })

  // 加载所有配置
  async function loadAllSettings() {
    settingsLoaded.value = false
    loading.value = true
    try {
      const [runtime, email, advanced, thresholds] = await Promise.all([
        opsAPI.getAlertRuntimeSettings(),
        opsAPI.getEmailNotificationConfig(),
        opsAPI.getAdvancedSettings(),
        opsAPI.getMetricThresholds(),
      ])
      runtimeSettings.value = runtime
      emailConfig.value = email
      advancedSettings.value = advanced
      // 兼容旧 payload：后端未返回该字段时补默认值，保证表单可绑定
      if (advancedSettings.value && !advancedSettings.value.openai_account_quota_auto_pause) {
        advancedSettings.value.openai_account_quota_auto_pause = {
          default_threshold_5h: 0,
          default_threshold_7d: 0,
        }
      }
      // 如果后端返回了阈值，使用后端的值；否则保持默认值
      if (thresholds && Object.keys(thresholds).length > 0) {
        metricThresholds.value = {
          sla_percent_min: thresholds.sla_percent_min ?? 99.5,
          ttft_p99_ms_max: thresholds.ttft_p99_ms_max ?? 500,
          request_error_rate_percent_max: thresholds.request_error_rate_percent_max ?? 5,
          upstream_error_rate_percent_max: thresholds.upstream_error_rate_percent_max ?? 5,
        }
      }
      settingsLoaded.value = true
    } catch (err: any) {
      console.error('[OpsSettingsDialog] Failed to load settings', err)
      appStore.showError(err?.response?.data?.detail || t('admin.ops.settings.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  // 监听弹窗打开
  watch(
    () => props.show,
    (show) => {
      if (show) {
        section.value = 'dataCollection'
        loadAllSettings()
      }
    },
  )

  // 邮件输入
  const alertRecipientInput = ref('')
  const reportRecipientInput = ref('')

  // 严重级别选项
  const severityOptions: Array<{ value: AlertSeverity | ''; label: string }> = [
    { value: '', label: t('admin.ops.email.minSeverityAll') },
    { value: 'critical', label: t('common.critical') },
    { value: 'warning', label: t('common.warning') },
    { value: 'info', label: t('common.info') },
  ]

  // 验证邮箱
  function isValidEmailAddress(email: string): boolean {
    return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)
  }

  // 添加收件人
  function addRecipient(target: 'alert' | 'report') {
    if (!emailConfig.value) return
    const raw = (target === 'alert' ? alertRecipientInput.value : reportRecipientInput.value).trim()
    if (!raw) return

    if (!isValidEmailAddress(raw)) {
      appStore.showError(t('common.invalidEmail'))
      return
    }

    const normalized = raw.toLowerCase()
    const list = target === 'alert' ? emailConfig.value.alert.recipients : emailConfig.value.report.recipients
    if (!list.includes(normalized)) {
      list.push(normalized)
    }
    if (target === 'alert') alertRecipientInput.value = ''
    else reportRecipientInput.value = ''
  }

  // 移除收件人
  function removeRecipient(target: 'alert' | 'report', email: string) {
    if (!emailConfig.value) return
    const list = target === 'alert' ? emailConfig.value.alert.recipients : emailConfig.value.report.recipients
    const idx = list.indexOf(email)
    if (idx >= 0) list.splice(idx, 1)
  }

  // OpenAI 账号配额自动暂停：后端按 0~1 分数存储，UI 按百分比(0~100)展示
  const quotaAutoPause5hPercent = computed<number | null>({
    get() {
      const v = advancedSettings.value?.openai_account_quota_auto_pause?.default_threshold_5h
      return v && v > 0 ? Math.round(v * 1000) / 10 : null
    },
    set(val) {
      if (!advancedSettings.value?.openai_account_quota_auto_pause) return
      advancedSettings.value.openai_account_quota_auto_pause.default_threshold_5h =
        val != null && val > 0 ? val / 100 : 0
    },
  })
  const quotaAutoPause7dPercent = computed<number | null>({
    get() {
      const v = advancedSettings.value?.openai_account_quota_auto_pause?.default_threshold_7d
      return v && v > 0 ? Math.round(v * 1000) / 10 : null
    },
    set(val) {
      if (!advancedSettings.value?.openai_account_quota_auto_pause) return
      advancedSettings.value.openai_account_quota_auto_pause.default_threshold_7d =
        val != null && val > 0 ? val / 100 : 0
    },
  })

  // 验证
  const validation = computed(() => {
    const errors: string[] = []

    // 验证运行时设置
    if (runtimeSettings.value) {
      const evalSeconds = runtimeSettings.value.evaluation_interval_seconds
      if (!Number.isFinite(evalSeconds) || evalSeconds < 1 || evalSeconds > 86400) {
        errors.push(t('admin.ops.runtime.validation.evalIntervalRange'))
      }
    }

    // 邮件配置: 启用但无收件人时不阻断保存, 保存时会自动禁用

    // 验证高级设置
    if (advancedSettings.value) {
      const { error_log_retention_days, minute_metrics_retention_days, hourly_metrics_retention_days } =
        advancedSettings.value.data_retention
      if (error_log_retention_days < 0 || error_log_retention_days > 365) {
        errors.push(t('admin.ops.settings.validation.retentionDaysRange'))
      }
      if (minute_metrics_retention_days < 0 || minute_metrics_retention_days > 365) {
        errors.push(t('admin.ops.settings.validation.retentionDaysRange'))
      }
      if (hourly_metrics_retention_days < 0 || hourly_metrics_retention_days > 365) {
        errors.push(t('admin.ops.settings.validation.retentionDaysRange'))
      }

      const { default_threshold_5h, default_threshold_7d } =
        advancedSettings.value.openai_account_quota_auto_pause
      if (
        default_threshold_5h < 0 ||
        default_threshold_5h > 1 ||
        default_threshold_7d < 0 ||
        default_threshold_7d > 1
      ) {
        errors.push(t('admin.ops.settings.validation.openaiQuotaAutoPauseRange'))
      }
    }

    // 验证指标阈值
    if (
      metricThresholds.value.sla_percent_min != null &&
      (metricThresholds.value.sla_percent_min < 0 || metricThresholds.value.sla_percent_min > 100)
    ) {
      errors.push(t('admin.ops.settings.validation.slaMinPercentRange'))
    }
    if (metricThresholds.value.ttft_p99_ms_max != null && metricThresholds.value.ttft_p99_ms_max < 0) {
      errors.push(t('admin.ops.settings.validation.ttftP99MaxRange'))
    }
    if (
      metricThresholds.value.request_error_rate_percent_max != null &&
      (metricThresholds.value.request_error_rate_percent_max < 0 ||
        metricThresholds.value.request_error_rate_percent_max > 100)
    ) {
      errors.push(t('admin.ops.settings.validation.requestErrorRateMaxRange'))
    }
    if (
      metricThresholds.value.upstream_error_rate_percent_max != null &&
      (metricThresholds.value.upstream_error_rate_percent_max < 0 ||
        metricThresholds.value.upstream_error_rate_percent_max > 100)
    ) {
      errors.push(t('admin.ops.settings.validation.upstreamErrorRateMaxRange'))
    }

    return { valid: errors.length === 0, errors }
  })

  // 保存所有配置
  async function saveAllSettings() {
    if (loading.value || !settingsLoaded.value || saving.value) return
    if (!validation.value.valid) {
      appStore.showError(validation.value.errors[0])
      return
    }

    saving.value = true
    try {
      // 无收件人时自动禁用邮件通知
      if (emailConfig.value) {
        if (emailConfig.value.alert.enabled && emailConfig.value.alert.recipients.length === 0) {
          emailConfig.value.alert.enabled = false
        }
        if (emailConfig.value.report.enabled && emailConfig.value.report.recipients.length === 0) {
          emailConfig.value.report.enabled = false
        }
      }
      await Promise.all([
        runtimeSettings.value ? opsAPI.updateAlertRuntimeSettings(runtimeSettings.value) : Promise.resolve(),
        emailConfig.value ? opsAPI.updateEmailNotificationConfig(emailConfig.value) : Promise.resolve(),
        advancedSettings.value ? opsAPI.updateAdvancedSettings(advancedSettings.value) : Promise.resolve(),
        opsAPI.updateMetricThresholds(metricThresholds.value),
      ])
      appStore.showSuccess(t('admin.ops.settings.saveSuccess'))
      emit('saved')
      emit('close')
    } catch (err: any) {
      console.error('[OpsSettingsDialog] Failed to save settings', err)
      appStore.showError(
        err?.response?.data?.message || err?.response?.data?.detail || t('admin.ops.settings.saveFailed'),
      )
    } finally {
      saving.value = false
    }
  }

  const $ = ui.bindings({
    t,
    emit,
    loading,
    settingsLoaded,
    saving,
    validation,
    saveAllSettings,
    sections,
    section,
    runtimeSettings,
    emailConfig,
    addRecipient,
    alertRecipientInput,
    removeRecipient,
    severityOptions,
    reportRecipientInput,
    metricThresholds,
    advancedSettings,
    quotaAutoPause5hPercent,
    quotaAutoPause7dPercent,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        'data-s-0f2db7886': '',
        show: ctx.props.show,
        title: $.t('admin.ops.settings.title'),
        width: 'extra-wide',
        onClose: () => {
          $.emit('close')
        },
        slots: {
          footer: () => (
            <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-14">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-0f2db7886': '',
                    variant: 'outline',
                    className: '',
                    onClick: () => {
                      $.emit('close')
                    },
                  })}
                >
                  {ui.text($.t('common.cancel'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-0f2db7886': '',
                    className: '',
                    disabled: $.loading || !$.settingsLoaded || $.saving || !$.validation.valid,
                    onClick: $.saveAllSettings,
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
      {$.loading ? (
        <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel">
          {ui.text($.t('common.loading'))}
        </div>
      ) : $.runtimeSettings && $.emailConfig && $.advancedSettings ? (
        <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-2">
          {!$.validation.valid ? (
            <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-3">
              {
                <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-4">
                  {ui.text($.t('admin.ops.settings.validation.title'))}
                </div>
              }
              {
                <ul data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__list">
                  {ui.list($.validation.errors, (msg) => (
                    <li key={msg} data-s-0f2db7886="">
                      {ui.text(msg)}
                    </li>
                  ))}
                </ul>
              }
            </div>
          ) : null}
          {
            <nav
              {...ui.dom({
                'data-s-0f2db7886': '',
                className: 'ops-policy-nav',
                'aria-label': $.t('admin.ops.settings.title'),
              })}
            >
              {ui.list($.sections, (item) => (
                <LiquidButton
                  key={item}
                  {...ui.props({
                    'data-s-0f2db7886': '',
                    variant: 'ghost',
                    type: 'button',
                    'aria-pressed': $.section === item,
                    onClick: () => {
                      $.section = item
                    },
                  })}
                >
                  {ui.text(
                    item === 'notifications'
                      ? $.t('admin.ops.notifications')
                      : $.t('admin.ops.settings.' + item),
                  )}
                </LiquidButton>
              ))}
            </nav>
          }
          {
            <div
              {...ui.dom({
                'data-s-0f2db7886': '',
                hidden: !($.section === 'dataCollection'),
                className: 'views-admin-ops-components-ops-settings-dialog__panel-5',
              })}
            >
              {
                <h4 data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__heading">
                  {ui.text($.t('admin.ops.settings.dataCollection'))}
                </h4>
              }
              {
                <div data-s-0f2db7886="">
                  {
                    <label data-s-0f2db7886="" className="input-label">
                      {ui.text($.t('admin.ops.settings.evaluationInterval'))}
                    </label>
                  }
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-0f2db7886': '',
                          type: 'number',
                          min: '1',
                          max: '86400',
                          className: 'input',
                        },
                        ui.control(
                          'input',
                          'number',
                          $.runtimeSettings.evaluation_interval_seconds,
                          ($next: any) => {
                            $.runtimeSettings!.evaluation_interval_seconds = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__description"
                    >
                      {ui.text($.t('admin.ops.settings.evaluationIntervalHint'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
          {
            <div
              {...ui.dom({
                'data-s-0f2db7886': '',
                hidden: !($.section === 'notifications'),
                className: 'views-admin-ops-components-ops-settings-dialog__panel-5',
              })}
            >
              {
                <h4 data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__heading">
                  {ui.text($.t('admin.ops.settings.alertConfig'))}
                </h4>
              }
              {
                <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-6">
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-7"
                    >
                      {
                        <div data-s-0f2db7886="">
                          {
                            <label
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__label"
                            >
                              {ui.text($.t('admin.ops.settings.enableAlert'))}
                            </label>
                          }
                        </div>
                      }
                      {
                        <Toggle
                          {...ui.props({
                            'data-s-0f2db7886': '',
                            modelValue: $.emailConfig.alert.enabled,
                            onUpdateModelValue: ($next: any) => {
                              $.emailConfig!.alert.enabled = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {$.emailConfig.alert.enabled ? (
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.alertRecipients'))}
                        </label>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-8"
                        >
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-0f2db7886': '',
                                  type: 'email',
                                  className: 'input',
                                  placeholder: $.t('admin.ops.settings.emailPlaceholder'),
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
                                'data-s-0f2db7886': '',
                                variant: 'outline',
                                className:
                                  'views-admin-ops-components-ops-settings-dialog__action',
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
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-9"
                        >
                          {ui.list($.emailConfig.alert.recipients, (email) => (
                            <span
                              key={email}
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__text"
                            >
                              {ui.text(email)}{' '}
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-0f2db7886': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-ops-components-ops-settings-dialog__action-2',
                                    onClick: () => {
                                      $.removeRecipient('alert', email)
                                    },
                                  })}
                                >
                                  {'×'}
                                </LiquidButton>
                              }
                            </span>
                          ))}
                        </div>
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description-2"
                        >
                          {ui.text($.t('admin.ops.settings.recipientsHint'))}
                        </p>
                      }
                    </div>
                  ) : null}
                  {$.emailConfig.alert.enabled ? (
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.minSeverity'))}
                        </label>
                      }
                      {
                        <Select
                          {...ui.props({
                            'data-s-0f2db7886': '',
                            options: $.severityOptions,
                            modelValue: $.emailConfig.alert.min_severity,
                            onUpdateModelValue: ($next: any) => {
                              $.emailConfig!.alert.min_severity = $next
                            },
                          })}
                        />
                      }
                    </div>
                  ) : null}
                </div>
              }
            </div>
          }
          {
            <div
              {...ui.dom({
                'data-s-0f2db7886': '',
                hidden: !($.section === 'notifications'),
                className: 'views-admin-ops-components-ops-settings-dialog__panel-5',
              })}
            >
              {
                <h4 data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__heading">
                  {ui.text($.t('admin.ops.settings.reportConfig'))}
                </h4>
              }
              {
                <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-6">
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-7"
                    >
                      {
                        <div data-s-0f2db7886="">
                          {
                            <label
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__label"
                            >
                              {ui.text($.t('admin.ops.settings.enableReport'))}
                            </label>
                          }
                        </div>
                      }
                      {
                        <Toggle
                          {...ui.props({
                            'data-s-0f2db7886': '',
                            modelValue: $.emailConfig.report.enabled,
                            onUpdateModelValue: ($next: any) => {
                              $.emailConfig!.report.enabled = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {$.emailConfig.report.enabled ? (
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.reportRecipients'))}
                        </label>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-8"
                        >
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-0f2db7886': '',
                                  type: 'email',
                                  className: 'input',
                                  placeholder: $.t('admin.ops.settings.emailPlaceholder'),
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
                                'data-s-0f2db7886': '',
                                variant: 'outline',
                                className:
                                  'views-admin-ops-components-ops-settings-dialog__action',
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
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-9"
                        >
                          {ui.list($.emailConfig.report.recipients, (email) => (
                            <span
                              key={email}
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__text"
                            >
                              {ui.text(email)}{' '}
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-0f2db7886': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    className: 'views-admin-ops-components-ops-settings-dialog__action-2',
                                    onClick: () => {
                                      $.removeRecipient('report', email)
                                    },
                                  })}
                                >
                                  {'×'}
                                </LiquidButton>
                              }
                            </span>
                          ))}
                        </div>
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description-2"
                        >
                          {ui.text($.t('admin.ops.settings.recipientsHint'))}
                        </p>
                      }
                    </div>
                  ) : null}
                  {$.emailConfig.report.enabled ? (
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-10"
                    >
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <label
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__label-2"
                            >
                              {ui.text($.t('admin.ops.settings.dailySummary'))}
                            </label>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.emailConfig.report.daily_summary_enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.emailConfig!.report.daily_summary_enabled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {$.emailConfig.report.daily_summary_enabled ? (
                        <div data-s-0f2db7886="">
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-0f2db7886': '',
                                  type: 'text',
                                  className: 'input',
                                  placeholder: '0 9 * * *',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.emailConfig.report.daily_summary_schedule,
                                  ($next: any) => {
                                    $.emailConfig!.report.daily_summary_schedule = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      ) : null}
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <label
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__label-2"
                            >
                              {ui.text($.t('admin.ops.settings.weeklySummary'))}
                            </label>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.emailConfig.report.weekly_summary_enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.emailConfig!.report.weekly_summary_enabled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {$.emailConfig.report.weekly_summary_enabled ? (
                        <div data-s-0f2db7886="">
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-0f2db7886': '',
                                  type: 'text',
                                  className: 'input',
                                  placeholder: '0 9 * * 1',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.emailConfig.report.weekly_summary_schedule,
                                  ($next: any) => {
                                    $.emailConfig!.report.weekly_summary_schedule = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              }
            </div>
          }
          {
            <div
              {...ui.dom({
                'data-s-0f2db7886': '',
                hidden: !($.section === 'metricThresholds'),
                className: 'views-admin-ops-components-ops-settings-dialog__panel-5',
              })}
            >
              {
                <h4 data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__heading">
                  {ui.text($.t('admin.ops.settings.metricThresholds'))}
                </h4>
              }
              {
                <p
                  data-s-0f2db7886=""
                  className="views-admin-ops-components-ops-settings-dialog__description-3"
                >
                  {ui.text($.t('admin.ops.settings.metricThresholdsHint'))}
                </p>
              }
              {
                <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-6">
                  {
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.slaMinPercent'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-0f2db7886': '',
                              type: 'number',
                              min: '0',
                              max: '100',
                              step: '0.1',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.metricThresholds.sla_percent_min,
                              ($next: any) => {
                                $.metricThresholds.sla_percent_min = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description"
                        >
                          {ui.text($.t('admin.ops.settings.slaMinPercentHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.ttftP99MaxMs'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-0f2db7886': '',
                              type: 'number',
                              min: '0',
                              step: '50',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.metricThresholds.ttft_p99_ms_max,
                              ($next: any) => {
                                $.metricThresholds.ttft_p99_ms_max = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description"
                        >
                          {ui.text($.t('admin.ops.settings.ttftP99MaxMsHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.requestErrorRateMaxPercent'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-0f2db7886': '',
                              type: 'number',
                              min: '0',
                              max: '100',
                              step: '0.1',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.metricThresholds.request_error_rate_percent_max,
                              ($next: any) => {
                                $.metricThresholds.request_error_rate_percent_max = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description"
                        >
                          {ui.text($.t('admin.ops.settings.requestErrorRateMaxPercentHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-0f2db7886="">
                      {
                        <label data-s-0f2db7886="" className="input-label">
                          {ui.text($.t('admin.ops.settings.upstreamErrorRateMaxPercent'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-0f2db7886': '',
                              type: 'number',
                              min: '0',
                              max: '100',
                              step: '0.1',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.metricThresholds.upstream_error_rate_percent_max,
                              ($next: any) => {
                                $.metricThresholds.upstream_error_rate_percent_max = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description"
                        >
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
            <section {...ui.dom({ 'data-s-0f2db7886': '', hidden: !($.section === 'advancedSettings') })}>
              {
                <div data-s-0f2db7886="" className="views-admin-ops-components-ops-settings-dialog__panel-11">
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.dataRetention'))}
                        </h5>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <label
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__label-2"
                            >
                              {ui.text($.t('admin.ops.settings.enableCleanup'))}
                            </label>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.data_retention.cleanup_enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.data_retention.cleanup_enabled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {$.advancedSettings.data_retention.cleanup_enabled ? (
                        <div data-s-0f2db7886="">
                          {
                            <label data-s-0f2db7886="" className="input-label">
                              {ui.text($.t('admin.ops.settings.cleanupSchedule'))}
                            </label>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-0f2db7886': '',
                                  type: 'text',
                                  className: 'input',
                                  placeholder: '0 2 * * *',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.advancedSettings.data_retention.cleanup_schedule,
                                  ($next: any) => {
                                    $.advancedSettings!.data_retention.cleanup_schedule = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {
                            <p
                              data-s-0f2db7886=""
                              className="views-admin-ops-components-ops-settings-dialog__description"
                            >
                              {ui.text($.t('admin.ops.settings.cleanupScheduleHint'))}
                            </p>
                          }
                        </div>
                      ) : null}
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-13"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label data-s-0f2db7886="" className="input-label">
                                  {ui.text($.t('admin.ops.settings.errorLogRetentionDays'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-0f2db7886': '',
                                      type: 'number',
                                      min: '0',
                                      max: '365',
                                      className: 'input',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.advancedSettings.data_retention.error_log_retention_days,
                                      ($next: any) => {
                                        $.advancedSettings!.data_retention.error_log_retention_days = $next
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
                            <div data-s-0f2db7886="">
                              {
                                <label data-s-0f2db7886="" className="input-label">
                                  {ui.text($.t('admin.ops.settings.minuteMetricsRetentionDays'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-0f2db7886': '',
                                      type: 'number',
                                      min: '0',
                                      max: '365',
                                      className: 'input',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.advancedSettings.data_retention.minute_metrics_retention_days,
                                      ($next: any) => {
                                        $.advancedSettings!.data_retention.minute_metrics_retention_days =
                                          $next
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
                            <div data-s-0f2db7886="">
                              {
                                <label data-s-0f2db7886="" className="input-label">
                                  {ui.text($.t('admin.ops.settings.hourlyMetricsRetentionDays'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-0f2db7886': '',
                                      type: 'number',
                                      min: '0',
                                      max: '365',
                                      className: 'input',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.advancedSettings.data_retention.hourly_metrics_retention_days,
                                      ($next: any) => {
                                        $.advancedSettings!.data_retention.hourly_metrics_retention_days =
                                          $next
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
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description-4"
                        >
                          {ui.text($.t('admin.ops.settings.retentionDaysHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.aggregation'))}
                        </h5>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.enableAggregation'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.aggregationHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.aggregation.aggregation_enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.aggregation.aggregation_enabled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.openaiQuotaAutoPause'))}
                        </h5>
                      }
                      {
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description-4"
                        >
                          {ui.text($.t('admin.ops.settings.openaiQuotaAutoPauseHint'))}
                        </p>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-10"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label data-s-0f2db7886="" className="input-label">
                                  {ui.text($.t('admin.ops.settings.openaiQuotaAutoPauseDefault5h'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-0f2db7886': '',
                                      type: 'number',
                                      min: '0',
                                      max: '100',
                                      step: '0.1',
                                      className: 'input',
                                      'data-testid': 'ops-quota-auto-pause-5h',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.quotaAutoPause5hPercent,
                                      ($next: any) => {
                                        $.quotaAutoPause5hPercent = $next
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
                            <div data-s-0f2db7886="">
                              {
                                <label data-s-0f2db7886="" className="input-label">
                                  {ui.text($.t('admin.ops.settings.openaiQuotaAutoPauseDefault7d'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-0f2db7886': '',
                                      type: 'number',
                                      min: '0',
                                      max: '100',
                                      step: '0.1',
                                      className: 'input',
                                      'data-testid': 'ops-quota-auto-pause-7d',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.quotaAutoPause7dPercent,
                                      ($next: any) => {
                                        $.quotaAutoPause7dPercent = $next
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
                        <p
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__description-4"
                        >
                          {ui.text($.t('admin.ops.settings.openaiQuotaAutoPauseThresholdHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.errorFiltering'))}
                        </h5>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreCountTokensErrors'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreCountTokensErrorsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.ignore_count_tokens_errors,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.ignore_count_tokens_errors = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreContextCanceled'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreContextCanceledHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.ignore_context_canceled,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.ignore_context_canceled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreNoAvailableAccounts'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreNoAvailableAccountsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.ignore_no_available_accounts,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.ignore_no_available_accounts = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreInsufficientBalanceErrors'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.ignoreInsufficientBalanceErrorsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.ignore_insufficient_balance_errors,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.ignore_insufficient_balance_errors = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.autoRefresh'))}
                        </h5>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.enableAutoRefresh'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.enableAutoRefreshHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.auto_refresh_enabled,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.auto_refresh_enabled = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {$.advancedSettings.auto_refresh_enabled ? (
                        <div data-s-0f2db7886="">
                          {
                            <label data-s-0f2db7886="" className="input-label">
                              {ui.text($.t('admin.ops.settings.refreshInterval'))}
                            </label>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                options: [
                                  {
                                    value: 15,
                                    label: $.t('admin.ops.settings.refreshInterval15s'),
                                  },
                                  {
                                    value: 30,
                                    label: $.t('admin.ops.settings.refreshInterval30s'),
                                  },
                                  {
                                    value: 60,
                                    label: $.t('admin.ops.settings.refreshInterval60s'),
                                  },
                                ],
                                modelValue: $.advancedSettings.auto_refresh_interval_seconds,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.auto_refresh_interval_seconds = $next
                                },
                              })}
                            />
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                  {
                    <div
                      data-s-0f2db7886=""
                      className="views-admin-ops-components-ops-settings-dialog__panel-12"
                    >
                      {
                        <h5
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__h5"
                        >
                          {ui.text($.t('admin.ops.settings.dashboardCards'))}
                        </h5>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.displayAlertEvents'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.displayAlertEventsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.display_alert_events,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.display_alert_events = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div
                          data-s-0f2db7886=""
                          className="views-admin-ops-components-ops-settings-dialog__panel-7"
                        >
                          {
                            <div data-s-0f2db7886="">
                              {
                                <label
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__label-2"
                                >
                                  {ui.text($.t('admin.ops.settings.displayOpenAITokenStats'))}
                                </label>
                              }
                              {
                                <p
                                  data-s-0f2db7886=""
                                  className="views-admin-ops-components-ops-settings-dialog__description"
                                >
                                  {ui.text($.t('admin.ops.settings.displayOpenAITokenStatsHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-0f2db7886': '',
                                modelValue: $.advancedSettings.display_openai_token_stats,
                                onUpdateModelValue: ($next: any) => {
                                  $.advancedSettings!.display_openai_token_stats = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </section>
          }
        </div>
      ) : null}
    </BaseDialog>
  )
})
