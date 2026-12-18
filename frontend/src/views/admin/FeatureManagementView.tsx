import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import Toggle from '@/components/common/Toggle'
import Select, { type SelectOption } from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { adminAPI } from '@/api'
import type { UpdateSettingsRequest } from '@/api/admin/settings'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import {
  SITE_BILLING_MODES,
  SITE_BILLING_MODE_I18N_KEYS,
  resolveSiteBillingMode,
  type SiteBillingMode,
} from '@/utils/siteBillingMode'
import { RouterLink } from '@/router/navigation'
import './FeatureManagementView.css'

import * as ui from '@/ui/view'

export default ui.view('FeatureManagementView', [], [], [], (_ctx) => {
  type EnabledKey =
    | 'channel_monitor_enabled'
    | 'available_channels_enabled'
    | 'model_plaza_enabled'
    | 'usage_guide_enabled'
    | 'image_workbench_enabled'
    | 'payment_enabled'
    | 'affiliate_enabled'
    | 'risk_control_enabled'
    | 'ops_monitoring_enabled'
    | 'support_tickets_enabled'
    | 'support_ticket_account_enabled'
    | 'support_ticket_refund_enabled'
  type VisibleKey =
    | 'channel_monitor_user_visible'
    | 'available_channels_user_visible'
    | 'model_plaza_user_visible'
    | 'payment_user_visible'
    | 'affiliate_user_visible'
    | 'support_tickets_user_visible'
  type FeatureState = Record<EnabledKey | VisibleKey, boolean>
  type FeatureDefinition = {
    id: string
    titleKey: string
    descriptionKey: string
    enabledKey: EnabledKey
    visibleKey?: VisibleKey
    secondaryKeys?: Array<{ key: EnabledKey; labelKey: string }>
    configPath: string
    icon: 'chart' | 'globe' | 'grid' | 'creditCard' | 'gift' | 'shield' | 'server' | 'clipboard' | 'document'
  }

  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const loading = ref(false)
  const loaded = ref(false)
  const saving = ref(new Set<string>())
  const siteBillingMode = ref<SiteBillingMode>('recharge_and_subscription')
  const state = reactive<FeatureState>({
    channel_monitor_enabled: true,
    channel_monitor_user_visible: true,
    available_channels_enabled: false,
    available_channels_user_visible: false,
    model_plaza_enabled: false,
    usage_guide_enabled: false,
    image_workbench_enabled: false,
    model_plaza_user_visible: false,
    payment_enabled: false,
    payment_user_visible: false,
    affiliate_enabled: false,
    affiliate_user_visible: false,
    risk_control_enabled: false,
    ops_monitoring_enabled: true,
    support_tickets_enabled: false,
    support_tickets_user_visible: false,
    support_ticket_account_enabled: true,
    support_ticket_refund_enabled: true,
  })

  const features: FeatureDefinition[] = [
    {
      id: 'channel-monitor',
      titleKey: 'admin.settings.features.channelMonitor.title',
      descriptionKey: 'admin.settings.features.channelMonitor.description',
      enabledKey: 'channel_monitor_enabled',
      visibleKey: 'channel_monitor_user_visible',
      configPath: '/admin/channels/monitor/settings',
      icon: 'chart',
    },
    {
      id: 'available-channels',
      titleKey: 'admin.settings.features.availableChannels.title',
      descriptionKey: 'admin.settings.features.availableChannels.description',
      enabledKey: 'available_channels_enabled',
      visibleKey: 'available_channels_user_visible',
      configPath: '/admin/channels/pricing',
      icon: 'globe',
    },
    {
      id: 'model-plaza',
      titleKey: 'admin.settings.features.modelPlaza.title',
      descriptionKey: 'admin.settings.features.modelPlaza.description',
      enabledKey: 'model_plaza_enabled',
      visibleKey: 'model_plaza_user_visible',
      configPath: '/admin/model-plaza/settings',
      icon: 'grid',
    },
    {
      id: 'usage-guide',
      titleKey: 'admin.settings.features.usageGuide.title',
      descriptionKey: 'admin.settings.features.usageGuide.description',
      enabledKey: 'usage_guide_enabled',
      configPath: '/admin/usage-guide/settings',
      icon: 'document',
    },
    {
      id: 'image-workbench',
      titleKey: 'admin.settings.features.imageWorkbench.title',
      descriptionKey: 'admin.settings.features.imageWorkbench.description',
      enabledKey: 'image_workbench_enabled',
      configPath: '/image-workbench',
      icon: 'grid',
    },
    {
      id: 'payment',
      titleKey: 'admin.settings.featureManagement.modules.payment',
      descriptionKey: 'admin.settings.featureManagement.moduleDescriptions.payment',
      enabledKey: 'payment_enabled',
      visibleKey: 'payment_user_visible',
      configPath: '/admin/orders/settings',
      icon: 'creditCard',
    },
    {
      id: 'support-tickets',
      titleKey: 'admin.settings.featureManagement.modules.supportTickets',
      descriptionKey: 'admin.settings.featureManagement.moduleDescriptions.supportTickets',
      enabledKey: 'support_tickets_enabled',
      visibleKey: 'support_tickets_user_visible',
      configPath: '/admin/tickets',
      icon: 'clipboard',
    },
    {
      id: 'affiliate',
      titleKey: 'admin.settings.features.affiliate.title',
      descriptionKey: 'admin.settings.features.affiliate.description',
      enabledKey: 'affiliate_enabled',
      visibleKey: 'affiliate_user_visible',
      configPath: '/admin/affiliates/settings',
      icon: 'gift',
    },
    {
      id: 'risk-control',
      titleKey: 'admin.settings.features.riskControl.title',
      descriptionKey: 'admin.settings.features.riskControl.description',
      enabledKey: 'risk_control_enabled',
      configPath: '/admin/risk-control',
      icon: 'shield',
    },
    {
      id: 'ops-monitoring',
      titleKey: 'admin.settings.featureManagement.modules.opsMonitoring',
      descriptionKey: 'admin.settings.featureManagement.moduleDescriptions.opsMonitoring',
      enabledKey: 'ops_monitoring_enabled',
      configPath: '/admin/ops/settings',
      icon: 'server',
    },
  ]

  const siteBillingModeOptions = computed<SelectOption[]>(() =>
    SITE_BILLING_MODES.map((mode) => ({
      value: mode,
      label: t(`admin.settings.features.siteBillingMode.options.${SITE_BILLING_MODE_I18N_KEYS[mode]}`),
    })),
  )
  const siteBillingModeLabel = computed(() =>
    t(
      `admin.settings.features.siteBillingMode.options.${SITE_BILLING_MODE_I18N_KEYS[siteBillingMode.value]}`,
    ),
  )
  const siteBillingModeHint = computed(() =>
    t(`admin.settings.features.siteBillingMode.hints.${SITE_BILLING_MODE_I18N_KEYS[siteBillingMode.value]}`),
  )

  async function load() {
    loading.value = true
    try {
      const settings = await adminSettingsStore.loadSettings()
      siteBillingMode.value = resolveSiteBillingMode(settings)
      for (const feature of features) {
        state[feature.enabledKey] = Boolean(settings[feature.enabledKey])
        if (feature.visibleKey) state[feature.visibleKey] = Boolean(settings[feature.visibleKey])
        for (const secondary of feature.secondaryKeys || [])
          state[secondary.key] = Boolean(settings[secondary.key])
      }
      loaded.value = true
    } catch {
      appStore.showError(t('admin.settings.featureManagement.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function updateSiteBillingMode(next: SiteBillingMode) {
    if (saving.value.has('site-billing-mode')) return
    const previous = siteBillingMode.value
    siteBillingMode.value = next
    saving.value = new Set(saving.value).add('site-billing-mode')
    try {
      const updated = await adminAPI.settings.updateSettings({ site_billing_mode: next })
      siteBillingMode.value = resolveSiteBillingMode(updated)
      await Promise.all([appStore.fetchPublicSettings(true), adminSettingsStore.fetch(true)])
    } catch {
      siteBillingMode.value = previous
      appStore.showError(t('admin.settings.featureManagement.saveFailed'))
    } finally {
      const nextSaving = new Set(saving.value)
      nextSaving.delete('site-billing-mode')
      saving.value = nextSaving
    }
  }

  function onSiteBillingModeChange(value: string | number | boolean | null) {
    const next = value as SiteBillingMode
    if (!SITE_BILLING_MODES.includes(next)) return
    void updateSiteBillingMode(next)
  }

  async function updateFeature(
    feature: FeatureDefinition,
    kind: 'enabled' | 'visible' | EnabledKey,
    next: boolean,
  ) {
    if (saving.value.has(feature.id)) return
    const beforeEnabled = state[feature.enabledKey]
    const beforeVisible = feature.visibleKey ? state[feature.visibleKey] : false
    const beforeSecondary = Object.fromEntries(
      (feature.secondaryKeys || []).map((item) => [item.key, state[item.key]]),
    ) as Partial<FeatureState>
    const payload: UpdateSettingsRequest = {}
    if (kind === 'enabled') {
      state[feature.enabledKey] = next
      payload[feature.enabledKey] = next
      if (!next && feature.visibleKey) {
        state[feature.visibleKey] = false
        payload[feature.visibleKey] = false
      }
    } else if (feature.visibleKey) {
      if (kind === 'visible') {
        state[feature.visibleKey] = next
        payload[feature.visibleKey] = next
      } else {
        state[kind] = next
        payload[kind] = next
      }
    } else if (kind !== 'visible') {
      state[kind] = next
      payload[kind] = next
    }

    saving.value = new Set(saving.value).add(feature.id)
    try {
      const updated = await adminAPI.settings.updateSettings(payload)
      state[feature.enabledKey] = Boolean(updated[feature.enabledKey])
      if (feature.visibleKey) state[feature.visibleKey] = Boolean(updated[feature.visibleKey])
      for (const secondary of feature.secondaryKeys || [])
        state[secondary.key] = Boolean(updated[secondary.key])
      await Promise.all([appStore.fetchPublicSettings(true), adminSettingsStore.fetch(true)])
    } catch {
      state[feature.enabledKey] = beforeEnabled
      if (feature.visibleKey) state[feature.visibleKey] = beforeVisible
      for (const secondary of feature.secondaryKeys || [])
        state[secondary.key] = Boolean(beforeSecondary[secondary.key])
      appStore.showError(t('admin.settings.featureManagement.saveFailed'))
    } finally {
      const nextSaving = new Set(saving.value)
      nextSaving.delete(feature.id)
      saving.value = nextSaving
    }
  }

  onMounted(load)

  const $ = ui.bindings({
    loading,
    load,
    t,
    loaded,
    siteBillingModeLabel,
    siteBillingModeHint,
    siteBillingMode,
    siteBillingModeOptions,
    saving,
    onSiteBillingModeChange,
    features,
    state,
    updateFeature,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-063598b8d': '',
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                'data-s-063598b8d': '',
                variant: 'outline',
                className: 'btn btn-secondary',
                type: 'button',
                disabled: $.loading,
                onClick: $.load,
              })}
            >
              {<Icon {...ui.props({ 'data-s-063598b8d': '', name: 'refresh', size: 'sm' })} />}{' '}
              {ui.text($.t('common.refresh'))}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <main data-s-063598b8d="" className="feature-management page-stack">
          {$.loading && !$.loaded ? (
            <LoadingState {...ui.props({ 'data-s-063598b8d': '', variant: 'page' })} />
          ) : (
            <section
              {...ui.dom({
                'data-s-063598b8d': '',
                className: 'feature-management__list',
                'aria-busy': $.loading,
              })}
            >
              {
                <article data-s-063598b8d="" className="feature-management__row">
                  {
                    <div data-s-063598b8d="" className="feature-management__identity">
                      {
                        <span data-s-063598b8d="" className="feature-management__icon">
                          {<Icon {...ui.props({ 'data-s-063598b8d': '', name: 'creditCard', size: 'md' })} />}
                        </span>
                      }
                      {
                        <div data-s-063598b8d="">
                          {
                            <div data-s-063598b8d="" className="feature-management__title-line">
                              {
                                <h2 data-s-063598b8d="">
                                  {ui.text($.t('admin.settings.features.siteBillingMode.title'))}
                                </h2>
                              }
                              {
                                <span data-s-063598b8d="" className="feature-management__status is-on">
                                  {ui.text($.siteBillingModeLabel)}
                                </span>
                              }
                            </div>
                          }
                          {
                            <p data-s-063598b8d="">
                              {ui.text($.t('admin.settings.features.siteBillingMode.description'))}
                            </p>
                          }
                          {
                            <p data-s-063598b8d="" className="feature-management__hint">
                              {ui.text($.siteBillingModeHint)}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      data-s-063598b8d=""
                      className="feature-management__controls feature-management__controls--billing-mode"
                    >
                      {
                        <label data-s-063598b8d="" className="feature-management__select-label">
                          {
                            <span data-s-063598b8d="">
                              {ui.text($.t('admin.settings.features.siteBillingMode.label'))}
                            </span>
                          }
                          {
                            <Select
                              {...ui.props({
                                'data-s-063598b8d': '',
                                modelValue: $.siteBillingMode,
                                options: $.siteBillingModeOptions,
                                disabled: $.saving.has('site-billing-mode'),
                                onUpdateModelValue: $.onSiteBillingModeChange,
                              })}
                            />
                          }
                        </label>
                      }
                    </div>
                  }
                </article>
              }
              {ui.list($.features, (feature) => (
                <article key={feature.id} data-s-063598b8d="" className="feature-management__row">
                  {
                    <div data-s-063598b8d="" className="feature-management__identity">
                      {
                        <span data-s-063598b8d="" className="feature-management__icon">
                          {<Icon {...ui.props({ 'data-s-063598b8d': '', name: feature.icon, size: 'md' })} />}
                        </span>
                      }
                      {
                        <div data-s-063598b8d="">
                          {
                            <div data-s-063598b8d="" className="feature-management__title-line">
                              {<h2 data-s-063598b8d="">{ui.text($.t(feature.titleKey))}</h2>}
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-063598b8d': '',
                                    className: [
                                      'feature-management__status',
                                      $.state[feature.enabledKey] ? 'is-on' : 'is-off',
                                    ],
                                  })}
                                >
                                  {ui.text(
                                    $.state[feature.enabledKey]
                                      ? $.t('admin.settings.featureManagement.running')
                                      : $.t('admin.settings.featureManagement.stopped'),
                                  )}
                                </span>
                              }
                              {feature.visibleKey ? (
                                <span
                                  {...ui.dom({
                                    'data-s-063598b8d': '',
                                    className: [
                                      'feature-management__status',
                                      $.state[feature.visibleKey] ? 'is-published' : 'is-draft',
                                    ],
                                  })}
                                >
                                  {ui.text(
                                    $.state[feature.visibleKey]
                                      ? $.t('admin.settings.featureManagement.published')
                                      : $.t('admin.settings.featureManagement.hidden'),
                                  )}
                                </span>
                              ) : null}
                            </div>
                          }
                          {<p data-s-063598b8d="">{ui.text($.t(feature.descriptionKey))}</p>}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-063598b8d="" className="feature-management__controls">
                      {
                        <label data-s-063598b8d="" className="feature-management__switch">
                          {
                            <span data-s-063598b8d="">
                              {ui.text($.t('admin.settings.featureManagement.enableFeature'))}
                            </span>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-063598b8d': '',
                                modelValue: $.state[feature.enabledKey],
                                disabled: $.saving.has(feature.id),
                                onUpdateModelValue: ($event: any) => {
                                  $.updateFeature(feature, 'enabled', $event)
                                },
                              })}
                            />
                          }
                        </label>
                      }
                      {feature.visibleKey ? (
                        <label data-s-063598b8d="" className="feature-management__switch">
                          {
                            <span data-s-063598b8d="">
                              {ui.text($.t('admin.settings.featureManagement.userVisible'))}
                            </span>
                          }
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-063598b8d': '',
                                modelValue: $.state[feature.visibleKey],
                                disabled: $.saving.has(feature.id) || !$.state[feature.enabledKey],
                                onUpdateModelValue: ($event: any) => {
                                  $.updateFeature(feature, 'visible', $event)
                                },
                              })}
                            />
                          }
                        </label>
                      ) : null}
                      {ui.list(feature.secondaryKeys, (secondary) => (
                        <label key={secondary.key} data-s-063598b8d="" className="feature-management__switch">
                          {<span data-s-063598b8d="">{ui.text($.t(secondary.labelKey))}</span>}
                          {
                            <Toggle
                              {...ui.props({
                                'data-s-063598b8d': '',
                                modelValue: $.state[secondary.key],
                                disabled: $.saving.has(feature.id) || !$.state[feature.enabledKey],
                                onUpdateModelValue: ($event: any) => {
                                  $.updateFeature(feature, secondary.key, $event)
                                },
                              })}
                            />
                          }
                        </label>
                      ))}
                      {
                        <RouterLink
                          {...ui.props({
                            'data-s-063598b8d': '',
                            className: 'btn btn-secondary feature-management__configure',
                            to: feature.configPath,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-063598b8d': '', name: 'cog', size: 'sm' })} />}{' '}
                          {ui.text($.t('admin.settings.featureManagement.configure'))}
                        </RouterLink>
                      }
                    </div>
                  }
                </article>
              ))}
            </section>
          )}
        </main>
      }
    </AppLayout>
  )
})
