import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { UserMonitorView } from '@/api/channelMonitor'
import { useChannelMonitorFormat, providerGradient } from '@/composables/useChannelMonitorFormat'
import { isChannelMonitorQuotaVisible } from '@/utils/featureFlags'
import ProviderIcon from './ProviderIcon'
import MonitorMetricPair from './MonitorMetricPair'
import MonitorAvailabilityRow from './MonitorAvailabilityRow'
import MonitorTimeline from './MonitorTimeline'
import MonitorQuotaView from '@/components/common/MonitorQuotaView'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorCard',
  ['item', 'window', 'availabilityValue', 'countdownSeconds'],
  ['onClick'],
  [],
  (ctx) => {
    // 图标配色与 utils/platformColors.ts 的平台色对齐（新 4 家）。
    const PROVIDER_TINT: Record<string, string> = {
      openai: 'components-user-monitor-monitor-card__state',
      anthropic: 'components-user-monitor-monitor-card__state-2',
      grok: 'components-user-monitor-monitor-card__state-4',
      kimi: 'components-user-monitor-monitor-card__state-6',
      zhipu: 'components-user-monitor-monitor-card__state-7',
      deepseek: 'components-user-monitor-monitor-card__state-8',
      minimax: 'components-user-monitor-monitor-card__state-6',
    }

    const props = ctx.inputs<{
      item: UserMonitorView
      window: '7d' | '15d' | '30d'
      availabilityValue: number | null
      countdownSeconds: number
    }>()

    const emit = ctx.events<{
      (e: 'click'): void
    }>()

    const { t } = useI18n()
    const { statusLabel, statusBadgeClass, providerLabel, providerBadgeClass, formatLatency } =
      useChannelMonitorFormat()

    const providerTintClass = computed(
      () => PROVIDER_TINT[props.item.provider] ?? 'components-user-monitor-monitor-card__state-9',
    )

    const quotaVisible = computed(() => isChannelMonitorQuotaVisible() && !!props.item.latest_quota)

    const availabilityLabel = computed(() => {
      const win = t(`channelStatus.windowTab.${props.window}`)
      return `${t('monitorCommon.availabilityPrefix')} · ${win}`
    })

    const extraModelsCountLabel = computed(() => {
      const count = props.item.extra_models?.length ?? 0
      if (count === 0) return undefined
      return t('monitorCommon.extraModelsCount', { n: count })
    })

    const $ = ui.bindings({
      emit,
      providerGradient,
      providerTintClass,
      providerBadgeClass,
      providerLabel,
      statusBadgeClass,
      statusLabel,
      t,
      formatLatency,
      quotaVisible,
      availabilityLabel,
      extraModelsCountLabel,
    })
    return () => (
      <LiquidButton
        {...ui.props({
          variant: 'ghost',
          type: 'button',
          className: 'components-user-monitor-monitor-card__action',
          onClick: () => {
            $.emit('click')
          },
        })}
      >
        {
          <div className="components-user-monitor-monitor-card__panel">
            {
              <span
                {...ui.dom({
                  className: [
                    'components-user-monitor-monitor-card__text',
                    [$.providerGradient(ctx.props.item.provider), $.providerTintClass],
                  ],
                })}
              >
                {<ProviderIcon {...ui.props({ provider: ctx.props.item.provider, size: 20 })} />}
              </span>
            }
            {
              <div className="components-user-monitor-monitor-card__panel-2">
                {
                  <div className="components-user-monitor-monitor-card__panel-3">
                    {ui.text(ctx.props.item.name)}
                  </div>
                }
                {
                  <div className="components-user-monitor-monitor-card__panel-4">
                    {
                      <span
                        {...ui.dom({
                          className: [
                            'components-user-monitor-monitor-card__text-2',
                            $.providerBadgeClass(ctx.props.item.provider),
                          ],
                        })}
                      >
                        {ui.text($.providerLabel(ctx.props.item.provider))}
                      </span>
                    }
                    {
                      <span className="components-user-monitor-monitor-card__text-3">
                        {ui.text(ctx.props.item.primary_model)}
                      </span>
                    }
                    {ctx.props.item.group_name ? (
                      <span className="components-user-monitor-monitor-card__text-4">
                        {ui.text(ctx.props.item.group_name)}
                      </span>
                    ) : null}
                  </div>
                }
              </div>
            }
            {
              <span
                {...ui.dom({
                  className: [
                    'components-user-monitor-monitor-card__text-5',
                    $.statusBadgeClass(ctx.props.item.primary_status),
                  ],
                })}
              >
                {ui.text($.statusLabel(ctx.props.item.primary_status))}
              </span>
            }
          </div>
        }
        {
          <MonitorMetricPair
            {...ui.props({
              primaryIcon: 'bolt',
              primaryLabel: $.t('monitorCommon.dialogLatency'),
              primaryValue: $.formatLatency(ctx.props.item.primary_latency_ms),
              primaryUnit: 'ms',
              secondaryIcon: 'globe',
              secondaryLabel: $.t('monitorCommon.endpointPing'),
              secondaryValue: $.formatLatency(ctx.props.item.primary_ping_latency_ms),
              secondaryUnit: 'ms',
            })}
          />
        }
        {$.quotaVisible ? (
          <MonitorQuotaView
            {...ui.props({
              snapshot: ctx.props.item.latest_quota,
              className: 'components-user-monitor-monitor-card__monitor-quota-view',
            })}
          />
        ) : null}
        {<div className="components-user-monitor-monitor-card__panel-5" />}
        {
          <MonitorAvailabilityRow
            {...ui.props({
              windowLabel: $.availabilityLabel,
              value: ctx.props.availabilityValue,
              samplesLabel: $.extraModelsCountLabel,
            })}
          />
        }
        {
          <MonitorTimeline
            {...ui.props({ buckets: ctx.props.item.timeline, countdownSeconds: ctx.props.countdownSeconds })}
          />
        }
      </LiquidButton>
    )
  },
)
