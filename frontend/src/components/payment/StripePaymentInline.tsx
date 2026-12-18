import { LiquidButton } from '@/components/liquid'
import { ref, onMounted, nextTick } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { paymentAPI } from '@/api/payment'
import { useAppStore } from '@/stores'
import { getPaymentPopupFeatures } from '@/components/payment/providerConfig'
import { formatCNY, formatPoints } from '@/utils/format'
import type { Stripe, StripeElements } from '@stripe/stripe-js'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'StripePaymentInline',
  ['orderId', 'amount', 'clientSecret', 'orderType', 'publishableKey', 'payAmount', 'currency'],
  ['onSuccess', 'onDone', 'onBack', 'onRedirect'],
  [],
  (ctx) => {
    // Stripe payment methods that open a popup (redirect or QR code)
    const POPUP_METHODS = new Set(['alipay', 'wechat_pay'])

    const props = ctx.inputs<{
      orderId: string
      amount: number
      clientSecret: string
      orderType?: 'balance' | 'subscription'
      publishableKey: string
      payAmount: number
      currency?: string
    }>()

    const emit = ctx.events<{
      success: []
      done: []
      back: []
      redirect: [orderId: string, payUrl: string]
    }>()

    const { t } = useI18n()
    const router = useRouter()
    const appStore = useAppStore()

    const stripeMount = ref<HTMLElement | null>(null)
    const loading = ref(true)
    const initError = ref('')
    const error = ref('')
    const submitting = ref(false)
    const cancelling = ref(false)
    const success = ref(false)
    const ready = ref(false)
    const selectedType = ref('')
    let stripeInstance: Stripe | null = null
    let elementsInstance: StripeElements | null = null

    onMounted(async () => {
      try {
        const { loadStripe } = await import('@stripe/stripe-js/pure')
        const stripe = await loadStripe(props.publishableKey)
        if (!stripe) {
          initError.value = t('payment.stripeLoadFailed')
          return
        }

        stripeInstance = stripe
        loading.value = false
        await nextTick()
        if (!stripeMount.value) return

        const isDark = document.documentElement.classList.contains('dark')
        const elements = stripe.elements({
          clientSecret: props.clientSecret,
          appearance: { theme: isDark ? 'night' : 'stripe', variables: { borderRadius: '8px' } },
        })
        elementsInstance = elements
        const paymentElement = elements.create('payment', {
          layout: 'tabs',
          paymentMethodOrder: ['alipay', 'wechat_pay', 'card', 'link'],
        } as Record<string, unknown>)
        paymentElement.mount(stripeMount.value)
        paymentElement.on('ready', () => {
          ready.value = true
        })
        paymentElement.on('change', (event: { value: { type: string } }) => {
          selectedType.value = event.value.type
        })
      } catch (err: unknown) {
        initError.value = extractI18nErrorMessage(err, t, 'payment.errors', t('payment.stripeLoadFailed'))
      } finally {
        loading.value = false
      }
    })

    async function handlePay() {
      if (!stripeInstance || !elementsInstance || submitting.value) return

      // Alipay / WeChat Pay: open popup for redirect or QR display
      if (POPUP_METHODS.has(selectedType.value)) {
        const popupUrl = router.resolve({
          path: '/payment/stripe-popup',
          query: {
            order_id: String(props.orderId),
            method: selectedType.value,
            amount: String(props.payAmount),
          },
        }).href
        const popup = window.open(popupUrl, 'paymentPopup', getPaymentPopupFeatures())

        const onReady = (event: MessageEvent) => {
          if (event.source !== popup || event.data?.type !== 'STRIPE_POPUP_READY') return
          window.removeEventListener('message', onReady)
          popup?.postMessage(
            {
              type: 'STRIPE_POPUP_INIT',
              clientSecret: props.clientSecret,
              publishableKey: props.publishableKey,
            },
            window.location.origin,
          )
        }
        window.addEventListener('message', onReady)

        emit('redirect', props.orderId, popupUrl)
        return
      }

      // Card / Link: confirm inline
      submitting.value = true
      error.value = ''
      try {
        const { error: stripeError } = await stripeInstance.confirmPayment({
          elements: elementsInstance,
          confirmParams: {
            return_url:
              window.location.origin + '/payment/result?order_id=' + props.orderId + '&status=success',
          },
          redirect: 'if_required',
        })
        if (stripeError) {
          error.value = stripeError.message || t('payment.result.failed')
        } else {
          success.value = true
          emit('success')
        }
      } catch (err: unknown) {
        error.value = extractI18nErrorMessage(err, t, 'payment.errors', t('payment.result.failed'))
      } finally {
        submitting.value = false
      }
    }

    async function handleCancel() {
      if (!props.orderId || cancelling.value) return
      cancelling.value = true
      try {
        await paymentAPI.cancelOrder(props.orderId)
        emit('back')
      } catch (err: unknown) {
        appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
      } finally {
        cancelling.value = false
      }
    }

    const $ = ui.bindings({
      loading,
      initError,
      t,
      formatPoints,
      formatCNY,
      success,
      error,
      submitting,
      ready,
      handlePay,
      cancelling,
      handleCancel,
    })
    return () => (
      <div className="components-payment-stripe-payment-inline__panel">
        {$.loading ? (
          <div className="components-payment-stripe-payment-inline__panel-2">
            {<div className="components-payment-stripe-payment-inline__panel-3" />}
          </div>
        ) : $.initError ? (
          <div className="components-payment-stripe-payment-inline__panel-4 card-body card">
            {<p className="components-payment-stripe-payment-inline__description">{ui.text($.initError)}</p>}
            {
              <LiquidButton
                {...ui.props({
                  variant: 'outline',
                  className: 'components-payment-stripe-payment-inline__action btn btn-secondary',
                  onClick: () => {
                    ctx.emit('back')
                  },
                })}
              >
                {ui.text($.t('payment.result.backToRecharge'))}
              </LiquidButton>
            }
          </div>
        ) : $.success ? (
          <div className="components-payment-stripe-payment-inline__panel-5 card-body card">
            {
              <div className="components-payment-stripe-payment-inline__panel-6">
                {
                  <div className="components-payment-stripe-payment-inline__panel-7">
                    {
                      <Icon
                        {...ui.props({
                          name: 'check',
                          size: 'lg',
                          className: 'components-payment-stripe-payment-inline__icon',
                        })}
                      />
                    }
                  </div>
                }
                {
                  <p className="components-payment-stripe-payment-inline__description-2">
                    {ui.text($.t('payment.result.success'))}
                  </p>
                }
                {
                  <div className="components-payment-stripe-payment-inline__panel-8">
                    {
                      <div className="components-payment-stripe-payment-inline__panel-9">
                        {
                          <div className="components-payment-stripe-payment-inline__panel-10">
                            {
                              <span className="components-payment-stripe-payment-inline__text">
                                {ui.text($.t('payment.orders.orderId'))}
                              </span>
                            }
                            {
                              <span className="components-payment-stripe-payment-inline__text-2">
                                {'#'}
                                {ui.text(ctx.props.orderId)}
                              </span>
                            }
                          </div>
                        }
                        {ctx.props.amount > 0 ? (
                          <div className="components-payment-stripe-payment-inline__panel-10">
                            {
                              <span className="components-payment-stripe-payment-inline__text">
                                {ui.text($.t('payment.orders.creditedPoints'))}
                              </span>
                            }
                            {
                              <span className="components-payment-stripe-payment-inline__text-2">
                                {ui.text($.formatPoints(ctx.props.amount))}
                              </span>
                            }
                          </div>
                        ) : null}
                        {
                          <div className="components-payment-stripe-payment-inline__panel-10">
                            {
                              <span className="components-payment-stripe-payment-inline__text">
                                {ui.text($.t('payment.orders.payAmount'))}
                              </span>
                            }
                            {
                              <span className="components-payment-stripe-payment-inline__text-2">
                                {ui.text($.formatCNY(ctx.props.payAmount))}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      className: 'btn btn-primary',
                      onClick: () => {
                        ctx.emit('done')
                      },
                    })}
                  >
                    {ui.text($.t('common.confirm'))}
                  </LiquidButton>
                }
              </div>
            }
          </div>
        ) : (
          <>
            {
              <div className="components-payment-stripe-payment-inline__panel-11 card">
                {
                  <div className="components-payment-stripe-payment-inline__panel-12">
                    {
                      <p className="components-payment-stripe-payment-inline__description-3">
                        {ui.text($.t('payment.actualPay'))}
                      </p>
                    }
                    {
                      <p className="components-payment-stripe-payment-inline__description-4">
                        {ui.text($.formatCNY(ctx.props.payAmount))}
                      </p>
                    }
                  </div>
                }
              </div>
            }
            {
              <div className="components-payment-stripe-payment-inline__panel-5 card-body card">
                {
                  <div
                    {...ui.dom({
                      ref: ctx.attach('stripeMount', stripeMount),
                      className: 'components-payment-stripe-payment-inline__panel-13',
                    })}
                  />
                }
                {$.error ? (
                  <p className="components-payment-stripe-payment-inline__description-5">
                    {ui.text($.error)}
                  </p>
                ) : null}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      className: 'components-payment-stripe-payment-inline__action-2 btn btn-stripe',
                      disabled: $.submitting || !$.ready,
                      onClick: $.handlePay,
                    })}
                  >
                    {$.submitting ? (
                      <span className="components-payment-stripe-payment-inline__text-3">
                        {<span className="components-payment-stripe-payment-inline__text-4" />}{' '}
                        {ui.text($.t('common.processing'))}
                      </span>
                    ) : (
                      <span>{ui.text($.t('payment.stripePay'))}</span>
                    )}
                  </LiquidButton>
                }
              </div>
            }
            {
              <LiquidButton
                {...ui.props({
                  variant: 'outline',
                  className: 'components-payment-stripe-payment-inline__action-3 btn btn-secondary',
                  disabled: $.cancelling,
                  onClick: $.handleCancel,
                })}
              >
                {ui.text($.cancelling ? $.t('common.processing') : $.t('payment.qr.cancelOrder'))}
              </LiquidButton>
            }
          </>
        )}
      </div>
    )
  },
)
