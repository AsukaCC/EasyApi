import LoadingState from '@/components/common/LoadingState'
import { useI18n } from '@/i18n'
import EmptyState from '@/components/common/EmptyState'
import Icon from '@/components/icons/Icon'
import { formatDateTime, formatPoints } from '@/utils/format'
import type { UsageLog } from '@/types'
import type { UserDashboardStats as UserStatsType } from '@/api/usage'
import { RouterLink } from '@/router/navigation'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardRecentUsage', ['stats', 'latest', 'loading'], [], ['loading'], (ctx) => {
  ctx.inputs<{
    stats: UserStatsType
    latest: UsageLog | null
    loading: boolean
  }>()
  const { t } = useI18n()
  const formatNumber = (n: number) => n.toLocaleString()
  const formatTokens = (n: number) => {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`
    if (n >= 1000) return `${(n / 1000).toFixed(1)}K`
    return n.toLocaleString()
  }

  const $ = ui.bindings({ t, formatNumber, formatPoints, formatTokens, formatDateTime })
  return () => (
    <div className="card">
      {
        <div className="components-user-dashboard-user-dashboard-recent-usage__panel">
          {
            <div>
              {
                <h2 className="components-user-dashboard-user-dashboard-recent-usage__heading">
                  {ui.text($.t('dashboard.requestSummary'))}
                </h2>
              }
              {
                <p className="components-user-dashboard-user-dashboard-recent-usage__description-2">
                  {ui.text($.t('dashboard.requestSummaryHint'))}
                </p>
              }
            </div>
          }
        </div>
      }
      {
        <div className="components-user-dashboard-user-dashboard-recent-usage__panel-2 card-body">
          {ctx.props.loading ? (
            <LoadingState
              {...ui.props({
                variant: 'section',
                size: 'lg',
                className: 'components-user-dashboard-user-dashboard-recent-usage__panel-3',
              })}
            />
          ) : ctx.props.stats.total_requests === 0 ? (
            <div className="components-user-dashboard-user-dashboard-recent-usage__panel-4">
              {
                <EmptyState
                  {...ui.props({
                    title: $.t('dashboard.noUsageRecords'),
                    description: $.t('dashboard.startUsingApi'),
                  })}
                />
              }
            </div>
          ) : (
            <div className="components-user-dashboard-user-dashboard-recent-usage__panel-5">
              {
                <div className="components-user-dashboard-user-dashboard-recent-usage__panel-6">
                  {
                    <div className="components-user-dashboard-user-dashboard-recent-usage__panel-7">
                      {
                        <div className="components-user-dashboard-user-dashboard-recent-usage__panel-8">
                          {
                            <Icon
                              {...ui.props({
                                name: 'chart',
                                size: 'md',
                                className: 'components-user-dashboard-user-dashboard-recent-usage__icon',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div>
                          {
                            <p className="components-user-dashboard-user-dashboard-recent-usage__description">
                              {ui.text($.t('dashboard.todayRequests'))}
                            </p>
                          }
                          {
                            <p className="components-user-dashboard-user-dashboard-recent-usage__description-3">
                              {ui.text($.formatNumber(ctx.props.stats.today_requests))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="components-user-dashboard-user-dashboard-recent-usage__panel-9">
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description">
                          {ui.text($.t('dashboard.totalRequests'))}
                        </p>
                      }
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description-3">
                          {ui.text($.formatNumber(ctx.props.stats.total_requests))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-user-dashboard-user-dashboard-recent-usage__panel-6">
                  {
                    <div>
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description">
                          {ui.text($.t('dashboard.todayCost'))}
                        </p>
                      }
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description-3">
                          {ui.text($.formatPoints(ctx.props.stats.today_actual_cost))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div className="components-user-dashboard-user-dashboard-recent-usage__panel-9">
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description">
                          {ui.text($.t('dashboard.todayTokens'))}
                        </p>
                      }
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description-3">
                          {ui.text($.formatTokens(ctx.props.stats.today_tokens))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {ctx.props.latest ? (
                <div className="components-user-dashboard-user-dashboard-recent-usage__panel-6">
                  {
                    <div>
                      {
                        <p className="components-user-dashboard-user-dashboard-recent-usage__description">
                          {ui.text($.t('dashboard.latestRequest'))}
                        </p>
                      }
                      {
                        <p
                          {...ui.dom({
                            className: 'components-user-dashboard-user-dashboard-recent-usage__description-2',
                            title: ctx.props.latest.model,
                          })}
                        >
                          {ui.text(ctx.props.latest.model || '-')}
                        </p>
                      }
                    </div>
                  }
                  {
                    <p className="components-user-dashboard-user-dashboard-recent-usage__description-2">
                      {ui.text($.formatDateTime(ctx.props.latest.created_at))}
                    </p>
                  }
                </div>
              ) : null}
              {
                <RouterLink
                  {...ui.props({
                    to: '/usage',
                    className: 'components-user-dashboard-user-dashboard-recent-usage__router-link',
                  })}
                >
                  {ui.text($.t('dashboard.viewAllUsage'))}{' '}
                  {<Icon {...ui.props({ name: 'arrowRight', size: 'sm' })} />}
                </RouterLink>
              }
            </div>
          )}
        </div>
      }
    </div>
  )
})
