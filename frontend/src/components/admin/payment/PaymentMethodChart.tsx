import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { CurrencyAmounts, PaymentMethodStats } from '@/types/payment'

import * as ui from '@/ui/view'

export default ui.view('PaymentMethodChart', ['methods'], [], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    methods: PaymentMethodStats[]
  }>()

  const colorMap: Record<string, string> = {
    alipay: 'status-fill--info',
    wxpay: 'status-fill--success',
    alipay_direct: 'status-fill--info',
    wxpay_direct: 'status-fill--success',
    stripe: 'status-fill--accent',
  }

  const barColorMap: Record<string, string> = {
    alipay: 'status-fill--info',
    wxpay: 'status-fill--success',
    alipay_direct: 'status-fill--info',
    wxpay_direct: 'status-fill--success',
    stripe: 'status-fill--accent',
  }

  const maxAmounts = computed<CurrencyAmounts>(() => {
    return props.methods.reduce<CurrencyAmounts>((maximums, method) => {
      for (const [currency, amount] of Object.entries(method.amount)) {
        maximums[currency] = Math.max(maximums[currency] || 0, amount)
      }
      return maximums
    }, {})
  })

  function sortedAmounts(amounts: CurrencyAmounts): [string, number][] {
    return Object.entries(amounts).sort(([left], [right]) => left.localeCompare(right))
  }

  function barWidth(currency: string, amount: number): number {
    return Math.min((amount / (maxAmounts.value[currency] || 1)) * 100, 100)
  }

  function formatMoney(currency: string, amount: number): string {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(amount)
  }

  const $ = ui.bindings({ t, colorMap, sortedAmounts, formatMoney, barColorMap, barWidth })
  return () => (
    <div className="components-admin-payment-payment-method-chart__panel card">
      {
        <h3 className="components-admin-payment-payment-method-chart__heading">
          {ui.text($.t('payment.admin.paymentDistribution'))}
        </h3>
      }
      {!ctx.props.methods?.length ? (
        <div className="components-admin-payment-payment-method-chart__panel-2">
          {ui.text($.t('payment.admin.noData'))}
        </div>
      ) : (
        <div className="components-admin-payment-payment-method-chart__panel-3">
          {ui.list(ctx.props.methods, (method) => (
            <div key={method.type} className="components-admin-payment-payment-method-chart__panel-4">
              {
                <div className="components-admin-payment-payment-method-chart__panel-5">
                  {
                    <div className="components-admin-payment-payment-method-chart__panel-6">
                      {
                        <span
                          {...ui.dom({
                            className: [
                              'components-admin-payment-payment-method-chart__text-5',
                              $.colorMap[method.type] ||
                                'components-admin-payment-payment-method-chart__text-6',
                            ],
                          })}
                        />
                      }
                      {
                        <span className="components-admin-payment-payment-method-chart__text">
                          {ui.text($.t('payment.methods.' + method.type, method.type))}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div className="components-admin-payment-payment-method-chart__panel-7">
                      {ui.list($.sortedAmounts(method.amount), ([currency, amount]) => (
                        <span
                          key={currency}
                          className="components-admin-payment-payment-method-chart__text-2"
                        >
                          {ui.text($.formatMoney(currency, amount))}
                        </span>
                      ))}
                      {
                        <span className="components-admin-payment-payment-method-chart__text-3">
                          {' ('}
                          {ui.text(method.count)}
                          {') '}
                        </span>
                      }
                    </div>
                  }
                </div>
              }
              {ui.list($.sortedAmounts(method.amount), ([currency, amount]) => (
                <div key={currency} className="components-admin-payment-payment-method-chart__panel-6">
                  {
                    <span className="components-admin-payment-payment-method-chart__text-4">
                      {ui.text(currency)}
                    </span>
                  }
                  {
                    <div className="components-admin-payment-payment-method-chart__panel-8">
                      {
                        <div
                          {...ui.dom({
                            className: [
                              'components-admin-payment-payment-method-chart__panel-9',
                              $.barColorMap[method.type] ||
                                'components-admin-payment-payment-method-chart__text-6',
                            ],
                            style: {
                              width: $.barWidth(currency, amount) + '%',
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              ))}
            </div>
          ))}
        </div>
      )}
    </div>
  )
})
