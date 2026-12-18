import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import Toggle from '@/components/common/Toggle'
import OpsRuntimeSettingsCard from '@/views/admin/ops/components/OpsRuntimeSettingsCard'
import OpsSettingsDialog from '@/views/admin/ops/components/OpsSettingsDialog'
import { adminAPI } from '@/api'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import './OpsFeatureSettingsView.css'

import * as ui from '@/ui/view'

export default ui.view('OpsFeatureSettingsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const loading = ref(true)
  const saving = ref(false)
  const showAdvanced = ref(false)
  const section = ref<'collection' | 'runtime'>('collection')
  const form = reactive({
    ops_realtime_monitoring_enabled: true,
    ops_query_mode_default: 'auto',
    ops_metrics_interval_seconds: 60,
  })

  const queryModeOptions = computed(() => [
    { value: 'auto', label: t('admin.ops.queryMode.auto') },
    { value: 'raw', label: t('admin.ops.queryMode.raw') },
    { value: 'preagg', label: t('admin.ops.queryMode.preagg') },
  ])

  async function load() {
    loading.value = true
    try {
      const settings = await adminSettingsStore.loadSettings()
      form.ops_realtime_monitoring_enabled = settings.ops_realtime_monitoring_enabled ?? true
      form.ops_query_mode_default = settings.ops_query_mode_default || 'auto'
      form.ops_metrics_interval_seconds = settings.ops_metrics_interval_seconds || 60
    } catch {
      appStore.showError(t('admin.settings.featureManagement.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function save() {
    const interval = Number(form.ops_metrics_interval_seconds)
    if (!Number.isInteger(interval) || interval < 60 || interval > 3600) {
      appStore.showError(t('admin.settings.featureManagement.opsSettings.intervalError'))
      return
    }
    saving.value = true
    try {
      await adminAPI.settings.updateSettings({
        ops_realtime_monitoring_enabled: form.ops_realtime_monitoring_enabled,
        ops_query_mode_default: form.ops_query_mode_default,
        ops_metrics_interval_seconds: interval,
      })
      await adminSettingsStore.fetch(true)
      appStore.showSuccess(t('common.saved'))
    } catch {
      appStore.showError(t('admin.settings.featureManagement.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({ t, loading, section, showAdvanced, form, queryModeOptions, saving, save })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-c6f527828': '',
        slots: {
          'header-actions': () => (
            <RouterLink
              {...ui.props({ 'data-s-c6f527828': '', className: 'btn btn-secondary', to: '/admin/ops' })}
            >
              {<Icon {...ui.props({ 'data-s-c6f527828': '', name: 'chart', size: 'sm' })} />}{' '}
              {ui.text($.t('admin.settings.featureManagement.opsSettings.openDashboard'))}
            </RouterLink>
          ),
        },
      })}
    >
      {
        <main data-s-c6f527828="" className="ops-feature-settings page-stack">
          {$.loading ? (
            <LoadingState {...ui.props({ 'data-s-c6f527828': '', variant: 'page' })} />
          ) : (
            <>
              {
                <nav
                  {...ui.dom({
                    'data-s-c6f527828': '',
                    className: 'ops-feature-settings__nav',
                    'aria-label': $.t('admin.ops.settings.title'),
                  })}
                >
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-c6f527828': '',
                        variant: 'ghost',
                        type: 'button',
                        'aria-pressed': $.section === 'collection',
                        onClick: () => {
                          $.section = 'collection'
                        },
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-c6f527828': '', name: 'chart', size: 'sm' })} />}
                      {ui.text($.t('admin.ops.collectionSettings'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-c6f527828': '',
                        variant: 'ghost',
                        type: 'button',
                        'aria-pressed': $.section === 'runtime',
                        onClick: () => {
                          $.section = 'runtime'
                        },
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-c6f527828': '', name: 'bell', size: 'sm' })} />}
                      {ui.text($.t('admin.ops.runtime.title'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-c6f527828': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.showAdvanced = true
                        },
                      })}
                    >
                      {<Icon {...ui.props({ 'data-s-c6f527828': '', name: 'cog', size: 'sm' })} />}
                      {ui.text($.t('admin.ops.policySettings'))}
                    </LiquidButton>
                  }
                </nav>
              }
              {
                <section
                  {...ui.dom({
                    'data-s-c6f527828': '',
                    hidden: !($.section === 'collection'),
                    className: 'ops-feature-settings__card',
                  })}
                >
                  {
                    <div data-s-c6f527828="" className="ops-feature-settings__row">
                      {
                        <div data-s-c6f527828="">
                          {
                            <h2 data-s-c6f527828="">
                              {ui.text($.t('admin.settings.featureManagement.opsSettings.realtime'))}
                            </h2>
                          }
                          {
                            <p data-s-c6f527828="">
                              {ui.text($.t('admin.settings.featureManagement.opsSettings.realtimeHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <Toggle
                          {...ui.props({
                            'data-s-c6f527828': '',
                            modelValue: $.form.ops_realtime_monitoring_enabled,
                            onUpdateModelValue: ($next: any) => {
                              $.form.ops_realtime_monitoring_enabled = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-c6f527828="" className="ops-feature-settings__field-grid">
                      {
                        <label data-s-c6f527828="">
                          {
                            <span data-s-c6f527828="">
                              {ui.text($.t('admin.settings.featureManagement.opsSettings.queryMode'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-c6f527828': '',
                                options: $.queryModeOptions,
                                modelValue: $.form.ops_query_mode_default,
                                onUpdateModelValue: ($next: any) => {
                                  $.form.ops_query_mode_default = $next
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {
                        <label data-s-c6f527828="">
                          {
                            <span data-s-c6f527828="">
                              {ui.text($.t('admin.settings.featureManagement.opsSettings.metricsInterval'))}
                            </span>
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-c6f527828': '',
                                  className: 'input',
                                  type: 'number',
                                  min: '60',
                                  max: '3600',
                                  step: '1',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.form.ops_metrics_interval_seconds,
                                  ($next: any) => {
                                    $.form.ops_metrics_interval_seconds = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                    </div>
                  }
                  {
                    <div data-s-c6f527828="" className="ops-feature-settings__actions">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-c6f527828': '',
                            type: 'button',
                            className: 'btn btn-primary',
                            disabled: $.saving,
                            onClick: $.save,
                          })}
                        >
                          {ui.text($.saving ? $.t('common.saving') : $.t('common.save'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </section>
              }
              {$.section === 'runtime' ? (
                <OpsRuntimeSettingsCard {...ui.props({ 'data-s-c6f527828': '' })} />
              ) : null}
            </>
          )}
          {
            <OpsSettingsDialog
              {...ui.props({
                'data-s-c6f527828': '',
                show: $.showAdvanced,
                onClose: () => {
                  $.showAdvanced = false
                },
                onSaved: () => {
                  $.showAdvanced = false
                },
              })}
            />
          }
        </main>
      }
    </AppLayout>
  )
})
