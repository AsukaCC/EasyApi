import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { CurrencyAmounts, DashboardStats } from '@/types/payment'

import * as ui from '@/ui/view'

export default ui.view('OrderStatsCards', ['stats'], [], [], (ctx) => {
  const { t } = useI18n()

  ctx.inputs<{
    stats: DashboardStats
  }>()

  function sortedAmounts(amounts: CurrencyAmounts): [string, number][] {
    return Object.entries(amounts).sort(([left], [right]) => left.localeCompare(right))
  }

  function formatMoney(currency: string, amount: number): string {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(amount)
  }

  const $ = ui.bindings({ t, sortedAmounts, formatMoney })
  return () => (
    <div className="components-admin-payment-order-stats-cards__panel">
      {
        <div className="components-admin-payment-order-stats-cards__panel-2 card">
          {
            <div className="components-admin-payment-order-stats-cards__panel-3">
              {
                <div className="components-admin-payment-order-stats-cards__panel-4">
                  {
                    <Icon
                      {...ui.props({
                        name: 'dollar',
                        size: 'md',
                        className: 'components-admin-payment-order-stats-cards__icon',
                        strokeWidth: 2,
                      })}
                    />
                  }
                </div>
              }
              {
                <div>
                  {
                    <p className="components-admin-payment-order-stats-cards__description">
                      {ui.text($.t('payment.admin.todayRevenue'))}
                    </p>
                  }
                  {ui.list($.sortedAmounts(ctx.props.stats.today_amount), ([currency, amount]) => (
                    <p key={currency} className="components-admin-payment-order-stats-cards__description-2">
                      {ui.text($.formatMoney(currency, amount))}
                    </p>
                  ))}
                  {
                    <p className="components-admin-payment-order-stats-cards__description-3">
                      {ui.text(ctx.props.stats.today_count)} {ui.text($.t('payment.admin.orders'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <div className="components-admin-payment-order-stats-cards__panel-2 card">
          {
            <div className="components-admin-payment-order-stats-cards__panel-3">
              {
                <div className="components-admin-payment-order-stats-cards__panel-5">
                  {
                    <Icon
                      {...ui.props({
                        name: 'creditCard',
                        size: 'md',
                        className: 'components-admin-payment-order-stats-cards__icon-2',
                        strokeWidth: 2,
                      })}
                    />
                  }
                </div>
              }
              {
                <div>
                  {
                    <p className="components-admin-payment-order-stats-cards__description">
                      {ui.text($.t('payment.admin.totalRevenue'))}
                    </p>
                  }
                  {ui.list($.sortedAmounts(ctx.props.stats.total_amount), ([currency, amount]) => (
                    <p key={currency} className="components-admin-payment-order-stats-cards__description-2">
                      {ui.text($.formatMoney(currency, amount))}
                    </p>
                  ))}
                  {
                    <p className="components-admin-payment-order-stats-cards__description-3">
                      {ui.text(ctx.props.stats.total_count)} {ui.text($.t('payment.admin.orders'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <div className="components-admin-payment-order-stats-cards__panel-2 card">
          {
            <div className="components-admin-payment-order-stats-cards__panel-3">
              {
                <div className="components-admin-payment-order-stats-cards__panel-6">
                  {
                    <Icon
                      {...ui.props({
                        name: 'chart',
                        size: 'md',
                        className: 'components-admin-payment-order-stats-cards__icon-3',
                        strokeWidth: 2,
                      })}
                    />
                  }
                </div>
              }
              {
                <div>
                  {
                    <p className="components-admin-payment-order-stats-cards__description">
                      {ui.text($.t('payment.admin.todayOrders'))}
                    </p>
                  }
                  {
                    <p className="components-admin-payment-order-stats-cards__description-2">
                      {ui.text(ctx.props.stats.today_count)}
                    </p>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <div className="components-admin-payment-order-stats-cards__panel-2 card">
          {
            <div className="components-admin-payment-order-stats-cards__panel-3">
              {
                <div className="components-admin-payment-order-stats-cards__panel-7">
                  {
                    <Icon
                      {...ui.props({
                        name: 'chart',
                        size: 'md',
                        className: 'components-admin-payment-order-stats-cards__icon-4',
                        strokeWidth: 2,
                      })}
                    />
                  }
                </div>
              }
              {
                <div>
                  {
                    <p className="components-admin-payment-order-stats-cards__description">
                      {ui.text($.t('payment.admin.avgAmount'))}
                    </p>
                  }
                  {ui.list($.sortedAmounts(ctx.props.stats.avg_amount), ([currency, amount]) => (
                    <p key={currency} className="components-admin-payment-order-stats-cards__description-2">
                      {ui.text($.formatMoney(currency, amount))}
                    </p>
                  ))}
                </div>
              }
            </div>
          }
        </div>
      }
    </div>
  )
})
