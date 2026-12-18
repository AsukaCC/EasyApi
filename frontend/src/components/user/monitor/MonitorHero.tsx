import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import AutoRefreshButton from '@/components/common/AutoRefreshButton'
export type MonitorWindow = '7d' | '15d' | '30d'
export type OverallStatus = 'operational' | 'degraded'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorHero',
  ['overallStatus', 'intervalSeconds', 'window', 'loading', 'autoRefresh'],
  ['onUpdateWindow', 'onRefresh'],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      overallStatus: OverallStatus
      intervalSeconds: number
      window: MonitorWindow
      loading: boolean
      autoRefresh?: {
        enabled: { value: boolean }
        intervalSeconds: { value: number }
        countdown: { value: number }
        intervals: readonly number[]
        setEnabled: (v: boolean) => void
        setInterval: (v: number) => void
      }
    }>()

    const emit = ctx.events<{
      (e: 'update:window', value: MonitorWindow): void
      (e: 'refresh'): void
    }>()

    const { t } = useI18n()

    const windowOptions = computed<{ value: MonitorWindow; label: string }[]>(() => [
      { value: '7d', label: t('channelStatus.windowTab.7d') },
      { value: '15d', label: t('channelStatus.windowTab.15d') },
      { value: '30d', label: t('channelStatus.windowTab.30d') },
    ])

    const overallLabel = computed(() => t(`channelStatus.overall.${props.overallStatus}`))

    const overallChipClass = computed(() => {
      switch (props.overallStatus) {
        case 'operational':
          return 'components-user-monitor-monitor-hero__state'
        case 'degraded':
        default:
          return 'components-user-monitor-monitor-hero__state-2'
      }
    })

    const overallDotClass = computed(() => {
      switch (props.overallStatus) {
        case 'operational':
          return 'components-user-monitor-monitor-hero__state-3'
        case 'degraded':
        default:
          return 'components-user-monitor-monitor-hero__state-4'
      }
    })

    const $ = ui.bindings({ windowOptions, emit, overallChipClass, overallDotClass, overallLabel, t })
    return () => (
      <section className="components-user-monitor-monitor-hero__section">
        {
          <div className="components-user-monitor-monitor-hero__panel">
            {
              <div role="tablist" className="components-user-monitor-monitor-hero__panel-2">
                {ui.list($.windowOptions, (opt) => (
                  <button
                    key={opt.value}
                    {...ui.dom({
                      type: 'button',
                      role: 'tab',
                      'aria-selected': ctx.props.window === opt.value,
                      className: [
                        'components-user-monitor-monitor-hero__action',
                        ctx.props.window === opt.value
                          ? 'components-user-monitor-monitor-hero__action-3'
                          : 'components-user-monitor-monitor-hero__action-4',
                      ],
                      onClick: () => {
                        $.emit('update:window', opt.value)
                      },
                    })}
                  >
                    {ui.text(opt.label)}
                  </button>
                ))}
              </div>
            }
            {
              <span
                {...ui.dom({ className: ['components-user-monitor-monitor-hero__text', $.overallChipClass] })}
              >
                {
                  <span
                    {...ui.dom({
                      className: ['components-user-monitor-monitor-hero__text-2', $.overallDotClass],
                    })}
                  />
                }{' '}
                {ui.text($.overallLabel)}
              </span>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: 'components-user-monitor-monitor-hero__action-2',
                  disabled: ctx.props.loading,
                  title: $.t('common.refresh'),
                  onClick: () => {
                    $.emit('refresh')
                  },
                })}
              >
                {
                  <Icon
                    {...ui.props({
                      name: 'refresh',
                      size: 'md',
                      className: ctx.props.loading ? 'components-user-monitor-monitor-hero__icon' : '',
                    })}
                  />
                }
              </LiquidButton>
            }
            {ctx.props.autoRefresh ? (
              <AutoRefreshButton
                {...ui.props({
                  enabled: ctx.props.autoRefresh.enabled.value,
                  intervalSeconds: ctx.props.autoRefresh.intervalSeconds.value,
                  countdown: ctx.props.autoRefresh.countdown.value,
                  intervals: ctx.props.autoRefresh.intervals,
                  onUpdateEnabled: ctx.props.autoRefresh.setEnabled,
                  onUpdateInterval: ctx.props.autoRefresh.setInterval,
                })}
              />
            ) : null}
          </div>
        }
      </section>
    )
  },
)
