import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { METHOD_ORDER, isBuiltInAlipayMethod, isBuiltInWxpayMethod } from './providerConfig'
import alipayIcon from '@/assets/icons/alipay.svg'
import wxpayIcon from '@/assets/icons/wxpay.svg'
import stripeIcon from '@/assets/icons/stripe.svg'
import airwallexIcon from '@/assets/icons/airwallex.svg'
import paymentIcon from '@/assets/icons/payment.svg'
export interface PaymentMethodOption {
  type: string
  display_name?: string
  fee_rate: number
  available: boolean
}
import './PaymentMethodSelector.css'

import * as ui from '@/ui/view'

export default ui.view('PaymentMethodSelector', ['methods', 'selected'], ['onSelect'], [], (ctx) => {
  const props = ctx.inputs<{
    methods: PaymentMethodOption[]
    selected: string
  }>()

  const emit = ctx.events<{
    select: [type: string]
  }>()

  const { t } = useI18n()

  const METHOD_ICONS: Record<string, string> = {
    alipay: alipayIcon,
    wxpay: wxpayIcon,
    stripe: stripeIcon,
    airwallex: airwallexIcon,
    credit_card: paymentIcon,
  }

  const sortedMethods = computed(() => {
    const order: readonly string[] = METHOD_ORDER
    return [...props.methods].sort((a, b) => {
      const ai = order.indexOf(a.type)
      const bi = order.indexOf(b.type)
      return (ai === -1 ? 999 : ai) - (bi === -1 ? 999 : bi)
    })
  })

  function methodIcon(type: string): string {
    if (isBuiltInAlipayMethod(type)) return METHOD_ICONS.alipay
    if (isBuiltInWxpayMethod(type)) return METHOD_ICONS.wxpay
    if (type === 'airwallex') return METHOD_ICONS.airwallex
    return METHOD_ICONS[type] || paymentIcon
  }

  function methodLabel(method: PaymentMethodOption): string {
    return method.display_name || t(`payment.methods.${method.type}`, method.type)
  }

  function methodSelectedClass(type: string): string {
    if (isBuiltInAlipayMethod(type))
      return 'components-payment-payment-method-selector__state method-btn--alipay'
    if (isBuiltInWxpayMethod(type))
      return 'components-payment-payment-method-selector__state-2 method-btn--wxpay'
    if (type === 'stripe') return 'components-payment-payment-method-selector__state-3 method-btn--stripe'
    if (type === 'airwallex')
      return 'components-payment-payment-method-selector__state-4 method-btn--airwallex'
    return 'components-payment-payment-method-selector__state-5 method-btn--default'
  }

  const $ = ui.bindings({ t, sortedMethods, methodLabel, methodSelectedClass, emit, methodIcon })
  return () => (
    <div data-s-d4213aaaa="" className="payment-method-selector-root">
      {
        <label
          data-s-d4213aaaa=""
          className="components-payment-payment-method-selector__label payment-method-selector-label"
        >
          {ui.text($.t('payment.paymentMethod'))}
        </label>
      }
      {
        <div
          data-s-d4213aaaa=""
          data-testid="payment-method-grid"
          className="components-payment-payment-method-selector__panel payment-method-grid"
        >
          {ui.list($.sortedMethods, (method) => (
            <LiquidButton
              key={method.type}
              {...ui.props({
                'data-s-d4213aaaa': '',
                variant: 'ghost',
                type: 'button',
                title: $.methodLabel(method),
                disabled: !method.available,
                className: [
                  'components-payment-payment-method-selector__action payment-method-btn',
                  !method.available
                    ? 'components-payment-payment-method-selector__action-2 payment-method-btn--disabled'
                    : ctx.props.selected === method.type
                      ? ['payment-method-btn--selected', $.methodSelectedClass(method.type)]
                      : 'components-payment-payment-method-selector__action-3',
                ],
                onClick: () => {
                  method.available && $.emit('select', method.type)
                },
              })}
            >
              {
                <span
                  data-s-d4213aaaa=""
                  className="components-payment-payment-method-selector__text payment-method-btn-content"
                >
                  {
                    <img
                      {...ui.dom({
                        'data-s-d4213aaaa': '',
                        src: $.methodIcon(method.type),
                        alt: $.methodLabel(method),
                        className: 'components-payment-payment-method-selector__image payment-method-icon',
                      })}
                    />
                  }
                  {
                    <span
                      data-s-d4213aaaa=""
                      className="components-payment-payment-method-selector__text-2 payment-method-info"
                    >
                      {
                        <span
                          data-s-d4213aaaa=""
                          data-testid="payment-method-label"
                          className="components-payment-payment-method-selector__text-3 payment-method-name"
                        >
                          {ui.text($.methodLabel(method))}
                        </span>
                      }
                      {method.fee_rate > 0 ? (
                        <span
                          data-s-d4213aaaa=""
                          className="components-payment-payment-method-selector__text-4 payment-method-fee"
                        >
                          {ui.text($.t('payment.fee'))} {ui.text(method.fee_rate)}
                          {'% '}
                        </span>
                      ) : null}
                    </span>
                  }
                </span>
              }
            </LiquidButton>
          ))}
        </div>
      }
    </div>
  )
})
