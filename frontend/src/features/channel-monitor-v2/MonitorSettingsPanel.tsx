import { LiquidButton, LiquidInput, LiquidCheckboxField, LiquidBadge } from '@/components/liquid'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Toggle from '@/components/common/Toggle'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'
import { getConfig, updateConfig, MONITOR_ERROR_CATEGORIES, type MonitorConfig } from '@/api/channelMonitorV2'
import { adminAPI } from '@/api/admin'
import type { AdminGroup } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('MonitorSettingsPanel', [], [], [], (_ctx) => {
  const { t, te } = useI18n()
  const appStore = useAppStore()
  const loading = ref(true)
  const saving = ref(false)
  const draft = ref<MonitorConfig | null>(null)
  const original = ref('')
  const groups = ref<AdminGroup[]>([])

  const dirty = computed(() => (draft.value ? JSON.stringify(draft.value) !== original.value : false))
  const namedModelCount = computed(
    () => draft.value?.platforms.filter((p) => p.enabled).reduce((sum, p) => sum + p.models.length, 0) || 0,
  )
  const errorCategories = MONITOR_ERROR_CATEGORIES
  const countedErrorCategoryCount = computed(
    () => errorCategories.length - (draft.value?.ignored_error_categories?.length || 0),
  )
  const defaultThresholds = {
    minimum_sample: 50,
    warning_error_rate: 0.05,
    critical_error_rate: 0.2,
    target_ttft_ms: 3000,
    warning_ttft_ms: 3000,
    critical_ttft_ms: 10000,
    // Higher is better: below 85% watch, below 60% critical.
    warning_cache_rate: 0.85,
    critical_cache_rate: 0.6,
    error_weight: 0.6,
    ttft_weight: 0.2,
    cache_weight: 0.2,
  }

  /** Factory ignored categories (matches backend DefaultChannelMonitorV2IgnoredErrorCategories). */
  const defaultIgnoredErrorCategories = [
    'authentication',
    'client_cancelled',
    'content_policy',
    'context_limit',
    'group_access',
    'model_unsupported',
    'not_found',
    'quota_or_balance',
  ] as const
  function percentModel(
    key: 'warning_error_rate' | 'critical_error_rate' | 'warning_cache_rate' | 'critical_cache_rate',
  ) {
    return computed({
      get: () => (draft.value?.health_thresholds?.[key] ?? defaultThresholds[key]) * 100,
      set: (value: number) => {
        if (!draft.value) return
        draft.value.health_thresholds[key] = Math.max(0, Math.min(100, Number(value) || 0)) / 100
      },
    })
  }
  const warningErrorPercent = percentModel('warning_error_rate')
  const criticalErrorPercent = percentModel('critical_error_rate')
  const warningCachePercent = percentModel('warning_cache_rate')
  const criticalCachePercent = percentModel('critical_cache_rate')

  function setModels(platform: MonitorConfig['platforms'][number], event: Event) {
    platform.models = [
      ...new Set(
        (event.target as HTMLInputElement).value
          .split(',')
          .map((v) => v.trim())
          .filter(Boolean),
      ),
    ].sort()
  }

  function toggleGroup(id: string) {
    if (!draft.value) return
    draft.value.group_ids = draft.value.group_ids.includes(id)
      ? draft.value.group_ids.filter((value) => value !== id)
      : [...draft.value.group_ids, id].sort()
  }

  function isCategoryIgnored(category: string): boolean {
    return Boolean(draft.value?.ignored_error_categories?.includes(category))
  }

  function toggleIgnoredCategory(category: string) {
    if (!draft.value) return
    const current = new Set(draft.value.ignored_error_categories || [])
    if (current.has(category)) current.delete(category)
    else current.add(category)
    draft.value.ignored_error_categories = [...current].sort()
  }

  function categoryLabel(category: string) {
    const key = `channelMonitorV2.errorCategories.${category}`
    return te(key) ? t(key) : category
  }

  function platformLabel(value: string) {
    return (
      (
        {
          anthropic: 'Claude',
          openai: 'OpenAI',
          grok: 'Grok',
          kimi: 'Kimi',
          zhipu: 'Zhipu',
          deepseek: 'DeepSeek',
          minimax: 'MiniMax',
        } as Record<string, string>
      )[value] || value
    )
  }

  function normalizeConfig(value: MonitorConfig): MonitorConfig {
    const ignored = value.ignored_error_categories
    return {
      ...value,
      health_thresholds: { ...defaultThresholds, ...(value.health_thresholds || {}) },
      // Preserve explicit empty arrays from the server (operator cleared all).
      ignored_error_categories: [...(ignored == null ? [...defaultIgnoredErrorCategories] : ignored)].sort(),
    }
  }

  async function load() {
    loading.value = true
    try {
      const [value, groupRows] = await Promise.all([getConfig(), adminAPI.groups.getAllIncludingInactive()])
      const normalized = normalizeConfig(value)
      draft.value = structuredClone(normalized)
      groups.value = groupRows
      original.value = JSON.stringify(normalized)
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.settings.loadFailed')))
    } finally {
      loading.value = false
    }
  }

  async function save() {
    if (!draft.value) return
    saving.value = true
    try {
      const payload = normalizeConfig(draft.value)
      const value = await updateConfig(payload)
      const normalized = normalizeConfig(value)
      draft.value = structuredClone(normalized)
      original.value = JSON.stringify(normalized)
      appStore.showSuccess(t('channelMonitorV2.settings.saveSuccess'))
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('channelMonitorV2.settings.saveFailed')))
      await load()
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({
    t,
    saving,
    dirty,
    save,
    loading,
    draft,
    platformLabel,
    setModels,
    groups,
    toggleGroup,
    errorCategories,
    isCategoryIgnored,
    toggleIgnoredCategory,
    categoryLabel,
    countedErrorCategoryCount,
    warningErrorPercent,
    criticalErrorPercent,
    warningCachePercent,
    criticalCachePercent,
    namedModelCount,
  })
  return () => (
    <section className="features-channel-monitor-v2-monitor-settings-panel__section">
      {
        <header className="features-channel-monitor-v2-monitor-settings-panel__header page-header">
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel">
              {
                <h2 className="features-channel-monitor-v2-monitor-settings-panel__heading page-title">
                  {
                    <span className="features-channel-monitor-v2-monitor-settings-panel__text">
                      {<Icon {...ui.props({ name: 'chart', size: 'sm' })} />}
                    </span>
                  }{' '}
                  {ui.text($.t('channelMonitorV2.settings.title'))}
                </h2>
              }
              {
                <p className="features-channel-monitor-v2-monitor-settings-panel__description page-description">
                  {ui.text($.t('channelMonitorV2.settings.description'))}
                </p>
              }
            </div>
          }
          {
            <LiquidButton
              {...ui.props({
                type: 'button',
                className: '',
                disabled: $.saving || !$.dirty,
                onClick: $.save,
              })}
            >
              {<Icon {...ui.props({ name: 'check', size: 'sm' })} />}{' '}
              {ui.text($.t('channelMonitorV2.settings.save'))}
            </LiquidButton>
          }
        </header>
      }
      {$.loading ? (
        <div className="features-channel-monitor-v2-monitor-settings-panel__panel-3 card monitor-glass-card">
          {
            <span className="features-channel-monitor-v2-monitor-settings-panel__text-2">
              {ui.text($.t('channelMonitorV2.settings.loading'))}
            </span>
          }
        </div>
      ) : $.draft ? (
        <>
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-4 card monitor-glass-card">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-5">
                  {
                    <div>
                      {
                        <strong className="features-channel-monitor-v2-monitor-settings-panel__strong">
                          {ui.text($.t('channelMonitorV2.settings.refreshTitle'))}
                        </strong>
                      }
                      {
                        <p className="features-channel-monitor-v2-monitor-settings-panel__description-2">
                          {ui.text($.t('channelMonitorV2.settings.refreshHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        className: 'features-channel-monitor-v2-monitor-settings-panel__panel-6 tabs',
                        role: 'group',
                        'aria-label': $.t('channelMonitorV2.settings.refreshAria'),
                      })}
                    >
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'features-channel-monitor-v2-monitor-settings-panel__action',
                              $.draft.refresh_interval_seconds === 60 ? 'tab-active' : '',
                            ],
                            onClick: () => {
                              $.draft!.refresh_interval_seconds = 60
                            },
                          })}
                        >
                          {' 1 '}
                          {ui.text($.t('common.minutes'))}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'features-channel-monitor-v2-monitor-settings-panel__action',
                              $.draft.refresh_interval_seconds === 300 ? 'tab-active' : '',
                            ],
                            onClick: () => {
                              $.draft!.refresh_interval_seconds = 300
                            },
                          })}
                        >
                          {' 5 '}
                          {ui.text($.t('common.minutes'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-7 card monitor-glass-card">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-8 card-header">
                  {
                    <h3 className="features-channel-monitor-v2-monitor-settings-panel__strong">
                      {ui.text($.t('channelMonitorV2.settings.platformsTitle'))}
                    </h3>
                  }
                  {
                    <p className="features-channel-monitor-v2-monitor-settings-panel__description-2">
                      {ui.text($.t('channelMonitorV2.settings.platformsHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-9">
                  {ui.list($.draft.platforms, (platform) => (
                    <div
                      key={platform.platform}
                      className="features-channel-monitor-v2-monitor-settings-panel__panel-10"
                    >
                      {
                        <Toggle
                          {...ui.props({
                            modelValue: platform.enabled,
                            onUpdateModelValue: ($next: any) => {
                              platform.enabled = $next
                            },
                          })}
                        />
                      }
                      {
                        <strong className="features-channel-monitor-v2-monitor-settings-panel__strong-2">
                          {ui.text($.platformLabel(platform.platform))}
                        </strong>
                      }
                      {
                        <LiquidInput
                          {...ui.dom({
                            className: 'input',
                            value: platform.models.join(', '),
                            type: 'text',
                            placeholder: $.t('channelMonitorV2.settings.modelsPlaceholder'),
                            onNativeChange: ($event: any) => {
                              $.setModels(platform, $event)
                            },
                          })}
                        />
                      }
                      {
                        <LiquidBadge
                          {...ui.props({
                            size: 'sm', variant: platform.models.length ? 'secondary' : 'info', className: 'features-channel-monitor-v2-monitor-settings-panel__text-3',
                          })}
                        >
                          {ui.text(
                            platform.models.length
                              ? $.t('channelMonitorV2.settings.badgeOther')
                              : $.t('channelMonitorV2.settings.badgeAllModels'),
                          )}
                        </LiquidBadge>
                      }
                    </div>
                  ))}
                </div>
              }
            </div>
          }
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-7 card monitor-glass-card">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-11 card-header">
                  {
                    <div>
                      {
                        <h3 className="features-channel-monitor-v2-monitor-settings-panel__strong">
                          {ui.text($.t('channelMonitorV2.settings.groupsTitle'))}
                        </h3>
                      }
                      {
                        <p className="features-channel-monitor-v2-monitor-settings-panel__description-2">
                          {ui.text(
                            $.draft.group_ids.length
                              ? $.t('channelMonitorV2.settings.groupsSelected', {
                                  count: $.draft.group_ids.length,
                                })
                              : $.t('channelMonitorV2.settings.groupsAll'),
                          )}
                        </p>
                      }
                    </div>
                  }
                  {$.draft.group_ids.length ? (
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        onClick: () => {
                          $.draft!.group_ids = []
                        },
                      })}
                    >
                      {ui.text($.t('channelMonitorV2.settings.groupsAll'))}
                    </LiquidButton>
                  ) : null}
                </div>
              }
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-12">
                  {
                    <div className="features-channel-monitor-v2-monitor-settings-panel__panel-13">
                      {ui.list($.groups, (group) => (
                        <label
                          key={group.id}
                          className="features-channel-monitor-v2-monitor-settings-panel__label"
                        >
                          {
                            <LiquidCheckboxField
                              {...ui.props({
                                type: 'checkbox',
                                className: 'features-channel-monitor-v2-monitor-settings-panel__field',
                                checked: $.draft!.group_ids.includes(group.id),
                                onNativeChange: () => {
                                  $.toggleGroup(group.id)
                                },
                              })}
                            />
                          }
                          {
                            <span className="features-channel-monitor-v2-monitor-settings-panel__text-4">
                              {ui.text(group.name)}
                            </span>
                          }
                          {
                            <small className="features-channel-monitor-v2-monitor-settings-panel__small">
                              {ui.text($.platformLabel(group.platform))}
                              {' · #'}
                              {ui.text(group.id)}
                            </small>
                          }
                        </label>
                      ))}
                    </div>
                  }
                  {$.groups.length === 0 ? (
                    <p className="features-channel-monitor-v2-monitor-settings-panel__description-3 empty-state">
                      {ui.text($.t('channelMonitorV2.settings.groupsEmpty'))}
                    </p>
                  ) : null}
                </div>
              }
            </div>
          }
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-7 card monitor-glass-card">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-8 card-header">
                  {
                    <h3 className="features-channel-monitor-v2-monitor-settings-panel__strong">
                      {ui.text($.t('channelMonitorV2.settings.errorsTitle'))}
                    </h3>
                  }
                  {
                    <p className="features-channel-monitor-v2-monitor-settings-panel__description-2">
                      {ui.text($.t('channelMonitorV2.settings.errorsHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-14">
                  {
                    <div className="features-channel-monitor-v2-monitor-settings-panel__panel-13">
                      {ui.list($.errorCategories, (category) => (
                        <label
                          key={category}
                          className="features-channel-monitor-v2-monitor-settings-panel__label"
                        >
                          {
                            <LiquidCheckboxField
                              {...ui.props({
                                type: 'checkbox',
                                className: 'features-channel-monitor-v2-monitor-settings-panel__field',
                                checked: $.isCategoryIgnored(category),
                                onNativeChange: () => {
                                  $.toggleIgnoredCategory(category)
                                },
                              })}
                            />
                          }
                          {
                            <span className="features-channel-monitor-v2-monitor-settings-panel__text-4">
                              {ui.text($.categoryLabel(category))}
                            </span>
                          }
                          {
                            <small className="features-channel-monitor-v2-monitor-settings-panel__small-2">
                              {ui.text(category)}
                            </small>
                          }
                        </label>
                      ))}
                    </div>
                  }
                </div>
              }
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-15">
                  {ui.text(
                    $.t('channelMonitorV2.settings.ignoredSummary', {
                      ignored: $.draft.ignored_error_categories?.length || 0,
                      counted: $.countedErrorCategoryCount,
                    }),
                  )}
                </div>
              }
            </div>
          }
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-7 card monitor-glass-card">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-8 card-header">
                  {
                    <h3 className="features-channel-monitor-v2-monitor-settings-panel__strong">
                      {ui.text($.t('channelMonitorV2.settings.healthTitle'))}
                    </h3>
                  }
                  {
                    <p className="features-channel-monitor-v2-monitor-settings-panel__description-2">
                      {ui.text($.t('channelMonitorV2.settings.healthHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-16">
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.minimumSample'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '1', max: '10000' },
                            ui.control(
                              'input',
                              'number',
                              $.draft.health_thresholds.minimum_sample,
                              ($next: any) => {
                                $.draft!.health_thresholds.minimum_sample = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.warningError'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '0', max: '100', step: '0.1' },
                            ui.control(
                              'input',
                              'number',
                              $.warningErrorPercent,
                              ($next: any) => {
                                $.warningErrorPercent = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.criticalError'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '0', max: '100', step: '0.1' },
                            ui.control(
                              'input',
                              'number',
                              $.criticalErrorPercent,
                              ($next: any) => {
                                $.criticalErrorPercent = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.targetTtft'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '1', step: '100' },
                            ui.control(
                              'input',
                              'number',
                              $.draft.health_thresholds.target_ttft_ms,
                              ($next: any) => {
                                $.draft!.health_thresholds.target_ttft_ms = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.warningTtft'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '1', step: '100' },
                            ui.control(
                              'input',
                              'number',
                              $.draft.health_thresholds.warning_ttft_ms,
                              ($next: any) => {
                                $.draft!.health_thresholds.warning_ttft_ms = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.criticalTtft'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '1', step: '100' },
                            ui.control(
                              'input',
                              'number',
                              $.draft.health_thresholds.critical_ttft_ms,
                              ($next: any) => {
                                $.draft!.health_thresholds.critical_ttft_ms = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.warningCache'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '0', max: '100', step: '0.1' },
                            ui.control(
                              'input',
                              'number',
                              $.warningCachePercent,
                              ($next: any) => {
                                $.warningCachePercent = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  }
                  {
                    <label className="features-channel-monitor-v2-monitor-settings-panel__label-2">
                      {
                        <span className="input-label">
                          {ui.text($.t('channelMonitorV2.settings.fields.criticalCache'))}
                        </span>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { className: 'input', type: 'number', min: '0', max: '100', step: '0.1' },
                            ui.control(
                              'input',
                              'number',
                              $.criticalCachePercent,
                              ($next: any) => {
                                $.criticalCachePercent = $next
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
            </div>
          }
          {
            <div className="features-channel-monitor-v2-monitor-settings-panel__panel-17">
              {
                <div className="features-channel-monitor-v2-monitor-settings-panel__panel-18">
                  {$.namedModelCount === 0
                    ? ui.text($.t('channelMonitorV2.settings.namedModelsEmpty'))
                    : ui.text(
                        $.t('channelMonitorV2.settings.namedModelsCount', {
                          count: $.namedModelCount,
                        }),
                      )}
                </div>
              }
            </div>
          }
        </>
      ) : null}
    </section>
  )
})
