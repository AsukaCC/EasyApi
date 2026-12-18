import { usePageLoading } from '@/composables/usePageLoading'
import { useI18n } from '@/i18n'
import type { UserMonitorView, UserMonitorDetail } from '@/api/channelMonitor'
import EmptyState from '@/components/common/EmptyState'
import MonitorCard from './MonitorCard'
import './MonitorCardGrid.css'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorCardGrid',
  ['items', 'window', 'countdownSeconds', 'loading', 'detailCache'],
  ['onCardClick'],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      items: UserMonitorView[]
      window: '7d' | '15d' | '30d'
      countdownSeconds: number
      loading: boolean
      detailCache: Record<string, UserMonitorDetail>
    }>()

    const emit = ctx.events<{
      (e: 'cardClick', item: UserMonitorView): void
    }>()

    const { t } = useI18n()
    usePageLoading(() => props.loading && props.items.length === 0)

    function resolveAvailability(item: UserMonitorView): number | null {
      if (props.window === '7d') {
        return item.availability_7d ?? null
      }
      const detail = props.detailCache[item.id]
      if (!detail) return null
      const primary = detail.models.find((m) => m.model === item.primary_model)
      if (!primary) return null
      return props.window === '15d' ? (primary.availability_15d ?? null) : (primary.availability_30d ?? null)
    }

    const $ = ui.bindings({ t, resolveAvailability, emit })
    return () => (
      <div data-s-39efa4db3="">
        {ctx.props.loading && ctx.props.items.length === 0 ? (
          <div data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel">
            {ui.list(6, (i) => (
              <div key={i} data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel-2">
                {
                  <div data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel-3">
                    {
                      <div
                        data-s-39efa4db3=""
                        className="components-user-monitor-monitor-card-grid__panel-4 loading-shimmer"
                      />
                    }
                    {
                      <div data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel-5">
                        {
                          <div
                            data-s-39efa4db3=""
                            className="components-user-monitor-monitor-card-grid__panel-6 loading-shimmer"
                          />
                        }
                        {
                          <div
                            data-s-39efa4db3=""
                            className="components-user-monitor-monitor-card-grid__panel-7 loading-shimmer"
                          />
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-39efa4db3=""
                        className="components-user-monitor-monitor-card-grid__panel-8 loading-shimmer"
                      />
                    }
                  </div>
                }
                {
                  <div data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel-9">
                    {
                      <div
                        data-s-39efa4db3=""
                        className="components-user-monitor-monitor-card-grid__panel-10 loading-shimmer"
                      />
                    }
                    {
                      <div
                        data-s-39efa4db3=""
                        className="components-user-monitor-monitor-card-grid__panel-10 loading-shimmer"
                      />
                    }
                  </div>
                }
                {
                  <div
                    data-s-39efa4db3=""
                    className="components-user-monitor-monitor-card-grid__panel-11 loading-shimmer"
                  />
                }
              </div>
            ))}
          </div>
        ) : ctx.props.items.length === 0 ? (
          <EmptyState
            {...ui.props({
              'data-s-39efa4db3': '',
              title: $.t('channelStatus.empty.title'),
              description: $.t('channelStatus.empty.description'),
            })}
          />
        ) : (
          <div data-s-39efa4db3="" className="components-user-monitor-monitor-card-grid__panel">
            {ui.list(ctx.props.items, (item) => (
              <MonitorCard
                key={item.id}
                {...ui.props({
                  'data-s-39efa4db3': '',
                  item: item,
                  window: ctx.props.window,
                  availabilityValue: $.resolveAvailability(item),
                  countdownSeconds: ctx.props.countdownSeconds,
                  onClick: () => {
                    $.emit('cardClick', item)
                  },
                })}
              />
            ))}
          </div>
        )}
      </div>
    )
  },
)
