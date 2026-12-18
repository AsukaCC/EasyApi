import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import DateRangePicker from '@/components/common/DateRangePicker'
import Select from '@/components/common/Select'
import D3DonutChart from '@/components/charts/d3/D3DonutChart'
import TokenUsageTrend from '@/components/charts/TokenUsageTrend'
import type { TrendDataPoint, ModelStat } from '@/types'
import {
  formatNumberLocaleString as formatNumber,
  formatPoints,
  formatTokensK as formatTokens,
  formatUSD,
} from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'UserDashboardCharts',
  ['loading', 'startDate', 'endDate', 'granularity', 'trend', 'models'],
  [
    'onUpdateStartDate',
    'onUpdateEndDate',
    'onUpdateGranularity',
    'onDateRangeChange',
    'onGranularityChange',
    'onRefresh',
  ],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      loading: boolean
      startDate: string
      endDate: string
      granularity: string
      trend: TrendDataPoint[]
      models: ModelStat[]
    }>()
    ctx.emit
    const { t } = useI18n()

    const modelData = computed(() =>
      !props.models?.length
        ? null
        : {
            labels: props.models.map((m: ModelStat) => m.model),
            datasets: [
              {
                data: props.models.map((m: ModelStat) => m.total_tokens),
                backgroundColor: [
                  '#3b82f6',
                  '#10b981',
                  '#f59e0b',
                  '#ef4444',
                  '#8b5cf6',
                  '#ec4899',
                  '#06b6d4',
                  '#84cc16',
                ],
              },
            ],
          },
    )

    const doughnutOptions = {
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: { display: false },
        tooltip: {
          callbacks: {
            label: (context: any) => `${context.label}: ${formatTokens(context.parsed)} tokens`,
          },
        },
      },
    }

    const $ = ui.bindings({
      t,
      modelData,
      doughnutOptions,
      formatNumber,
      formatTokens,
      formatPoints,
      formatUSD,
    })
    return () => (
      <div className="components-user-dashboard-user-dashboard-charts__panel">
        {
          <div className="components-user-dashboard-user-dashboard-charts__panel-2 card">
            {
              <div className="components-user-dashboard-user-dashboard-charts__panel-3">
                {
                  <div className="components-user-dashboard-user-dashboard-charts__panel-4">
                    {
                      <span className="components-user-dashboard-user-dashboard-charts__text">
                        {ui.text($.t('dashboard.timeRange'))}
                        {':'}
                      </span>
                    }
                    {
                      <DateRangePicker
                        {...ui.props({
                          startDate: ctx.props.startDate,
                          endDate: ctx.props.endDate,
                          onUpdateStartDate: ($event: any) => {
                            ctx.emit('update:startDate', $event)
                          },
                          onUpdateEndDate: ($event: any) => {
                            ctx.emit('update:endDate', $event)
                          },
                          onChange: ($event: any) => {
                            ctx.emit('dateRangeChange', $event)
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('refresh')
                      },
                      disabled: ctx.props.loading,
                      className: 'btn btn-secondary',
                    })}
                  >
                    {ui.text($.t('common.refresh'))}
                  </LiquidButton>
                }
                {
                  <div className="components-user-dashboard-user-dashboard-charts__panel-5">
                    {
                      <span className="components-user-dashboard-user-dashboard-charts__text">
                        {ui.text($.t('dashboard.granularity'))}
                        {':'}
                      </span>
                    }
                    {
                      <div className="components-user-dashboard-user-dashboard-charts__panel-6">
                        {
                          <Select
                            {...ui.props({
                              modelValue: ctx.props.granularity,
                              options: [
                                {
                                  value: 'day',
                                  label: $.t('dashboard.day'),
                                },
                                {
                                  value: 'hour',
                                  label: $.t('dashboard.hour'),
                                },
                              ],
                              onUpdateModelValue: ($event: any) => {
                                ctx.emit('update:granularity', $event)
                              },
                              onChange: () => {
                                ctx.emit('granularityChange')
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
          </div>
        }
        {
          <div className="components-user-dashboard-user-dashboard-charts__panel-7">
            {
              <div className="components-user-dashboard-user-dashboard-charts__panel-8 card">
                {ctx.props.loading ? (
                  <LoadingState
                    {...ui.props({
                      variant: 'section',
                      size: 'md',
                      className: 'components-user-dashboard-user-dashboard-charts__panel-9',
                    })}
                  />
                ) : null}
                {
                  <h3 className="components-user-dashboard-user-dashboard-charts__heading">
                    {ui.text($.t('dashboard.modelDistribution'))}
                  </h3>
                }
                {
                  <div className="components-user-dashboard-user-dashboard-charts__panel-10">
                    {
                      <div className="components-user-dashboard-user-dashboard-charts__panel-11">
                        {$.modelData ? (
                          <D3DonutChart {...ui.props({ data: $.modelData, options: $.doughnutOptions })} />
                        ) : (
                          <div className="components-user-dashboard-user-dashboard-charts__panel-12">
                            {ui.text($.t('dashboard.noDataAvailable'))}
                          </div>
                        )}
                      </div>
                    }
                    {
                      <div className="components-user-dashboard-user-dashboard-charts__panel-13">
                        {
                          <table className="components-user-dashboard-user-dashboard-charts__table">
                            {
                              <thead>
                                {
                                  <tr className="components-user-dashboard-user-dashboard-charts__row">
                                    {
                                      <th className="components-user-dashboard-user-dashboard-charts__heading-2">
                                        {ui.text($.t('dashboard.model'))}
                                      </th>
                                    }
                                    {
                                      <th className="components-user-dashboard-user-dashboard-charts__heading-3">
                                        {ui.text($.t('dashboard.requests'))}
                                      </th>
                                    }
                                    {
                                      <th className="components-user-dashboard-user-dashboard-charts__heading-3">
                                        {ui.text($.t('dashboard.tokens'))}
                                      </th>
                                    }
                                    {
                                      <th className="components-user-dashboard-user-dashboard-charts__heading-3">
                                        {ui.text($.t('dashboard.actual'))}
                                      </th>
                                    }
                                    {
                                      <th className="components-user-dashboard-user-dashboard-charts__heading-3">
                                        {ui.text($.t('dashboard.standard'))}
                                      </th>
                                    }
                                  </tr>
                                }
                              </thead>
                            }
                            {
                              <tbody>
                                {ui.list(ctx.props.models, (model) => (
                                  <tr
                                    key={model.model}
                                    className="components-user-dashboard-user-dashboard-charts__row-2"
                                  >
                                    {
                                      <td
                                        {...ui.dom({
                                          className: 'components-user-dashboard-user-dashboard-charts__cell',
                                          title: model.model,
                                        })}
                                      >
                                        {ui.text(model.model)}
                                      </td>
                                    }
                                    {
                                      <td className="components-user-dashboard-user-dashboard-charts__cell-2">
                                        {ui.text($.formatNumber(model.requests))}
                                      </td>
                                    }
                                    {
                                      <td className="components-user-dashboard-user-dashboard-charts__cell-2">
                                        {ui.text($.formatTokens(model.total_tokens))}
                                      </td>
                                    }
                                    {
                                      <td className="components-user-dashboard-user-dashboard-charts__cell-3">
                                        {ui.text($.formatPoints(model.actual_cost))}
                                      </td>
                                    }
                                    {
                                      <td className="components-user-dashboard-user-dashboard-charts__cell-4">
                                        {ui.text($.formatUSD(model.cost))}
                                      </td>
                                    }
                                  </tr>
                                ))}
                              </tbody>
                            }
                          </table>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            }
            {<TokenUsageTrend {...ui.props({ trendData: ctx.props.trend, loading: ctx.props.loading })} />}
          </div>
        }
      </div>
    )
  },
)
