import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { Provider } from '@/api/admin/channelMonitor'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { PROVIDER_OPENAI } from '@/constants/channelMonitor'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorFiltersBar',
  ['loading', 'search', 'provider', 'enabled'],
  [
    'onReload',
    'onCreate',
    'onManageTemplates',
    'onSearchInput',
    'onUpdateSearch',
    'onUpdateProvider',
    'onUpdateEnabled',
  ],
  ['loading'],
  (ctx) => {
    ctx.inputs<{
      loading: boolean
    }>()

    ctx.events<{
      (e: 'reload'): void
      (e: 'create'): void
      (e: 'manage-templates'): void
      (e: 'search-input'): void
    }>()

    const search = ctx.model<string>('search', { required: true })
    const provider = ctx.model<Provider | ''>('provider', { required: true })
    const enabled = ctx.model<'' | 'true' | 'false'>('enabled', { required: true })

    const { t } = useI18n()

    const providerFilterOptions = computed(() => [
      { value: '', label: t('admin.channelMonitor.allProviders') },
      { value: PROVIDER_OPENAI, label: t('monitorCommon.providers.openai') },
    ])

    const enabledFilterOptions = computed(() => [
      { value: '', label: t('admin.channelMonitor.allStatus') },
      { value: 'true', label: t('admin.channelMonitor.onlyEnabled') },
      { value: 'false', label: t('admin.channelMonitor.onlyDisabled') },
    ])

    const $ = ui.bindings({ t, search, providerFilterOptions, provider, enabledFilterOptions, enabled })
    return () => (
      <div className="components-admin-monitor-monitor-filters-bar__panel">
        {
          <div className="components-admin-monitor-monitor-filters-bar__panel-2">
            {
              <div className="components-admin-monitor-monitor-filters-bar__panel-3">
                {
                  <Icon
                    {...ui.props({
                      name: 'search',
                      size: 'md',
                      className: 'components-admin-monitor-monitor-filters-bar__icon',
                    })}
                  />
                }
                {
                  <input
                    {...ui.dom(
                      {
                        type: 'text',
                        placeholder: $.t('admin.channelMonitor.searchPlaceholder'),
                        className: 'components-admin-monitor-monitor-filters-bar__field input',
                        onInput: () => {
                          ctx.emit('search-input')
                        },
                      },
                      ui.control(
                        'input',
                        'text',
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
              </div>
            }
            {
              <Select
                {...ui.props({
                  options: $.providerFilterOptions,
                  placeholder: $.t('admin.channelMonitor.allProviders'),
                  className: 'components-admin-monitor-monitor-filters-bar__field-2',
                  onChange: () => {
                    ctx.emit('reload')
                  },
                  modelValue: $.provider,
                  onUpdateModelValue: ($next: any) => {
                    $.provider = $next
                  },
                })}
              />
            }
            {
              <Select
                {...ui.props({
                  options: $.enabledFilterOptions,
                  placeholder: $.t('admin.channelMonitor.enabledFilter'),
                  className: 'components-admin-monitor-monitor-filters-bar__field-3',
                  onChange: () => {
                    ctx.emit('reload')
                  },
                  modelValue: $.enabled,
                  onUpdateModelValue: ($next: any) => {
                    $.enabled = $next
                  },
                })}
              />
            }
          </div>
        }
        {
          <div className="components-admin-monitor-monitor-filters-bar__panel-4">
            {
              <LiquidButton
                {...ui.props({
                  variant: 'outline',
                  onClick: () => {
                    ctx.emit('reload')
                  },
                  disabled: ctx.props.loading,
                  className: 'btn btn-secondary',
                  title: $.t('common.refresh'),
                })}
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'refresh',
                      size: 'md',
                      className: ctx.props.loading
                        ? 'components-admin-monitor-monitor-filters-bar__icon-3'
                        : '',
                    })}
                  />
                }
              </LiquidButton>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'outline',
                  onClick: () => {
                    ctx.emit('manage-templates')
                  },
                  className: 'btn btn-secondary',
                  title: $.t('admin.channelMonitor.template.manageButton'),
                })}
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'cog',
                      size: 'md',
                      className: 'components-admin-monitor-monitor-filters-bar__icon-2',
                    })}
                  />
                }{' '}
                {ui.text($.t('admin.channelMonitor.template.manageButton'))}
              </LiquidButton>
            }
            {
              <LiquidButton
                {...ui.props({
                  onClick: () => {
                    ctx.emit('create')
                  },
                  className: 'btn btn-primary',
                })}
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'plus',
                      size: 'md',
                      className: 'components-admin-monitor-monitor-filters-bar__icon-2',
                    })}
                  />
                }{' '}
                {ui.text($.t('admin.channelMonitor.createButton'))}
              </LiquidButton>
            }
          </div>
        }
      </div>
    )
  },
)
