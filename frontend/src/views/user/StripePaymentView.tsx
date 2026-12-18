import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, computed, nextTick, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import { usePaymentStore } from '@/stores/payment'
import { paymentAPI } from '@/api/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { isMobileDevice } from '@/utils/device'
import { formatPaymentAmount, normalizePaymentCurrency } from '@/components/payment/currency'
import { PAYMENT_RECOVERY_STORAGE_KEY, readPaymentRecoverySnapshot } from '@/components/payment/paymentFlow'
import type { PaymentOrder } from '@/types/payment'
import type { Stripe, StripeElements } from '@stripe/stripe-js'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('StripePaymentView', [], [], [], (_ctx) => {
  const i18n = useI18n()
  const { t } = i18n
  const route = useRoute()
  const router = useRouter()
  const paymentStore = usePaymentStore()

  // 弹窗模式：指定支付宝或微信方式时跳过 AppLayout
  const isPopup = computed(() => !!route.query.method)

  const loading = ref(true)
  const initError = ref('')
  const stripeError = ref('')
  const stripeSubmitting = ref(false)
  const stripeSuccess = ref(false)
  const stripeReady = ref(false)
  const order = ref<PaymentOrder | null>(null)
  const currency = ref('CNY')
  const wechatQrUrl = ref('')
  const redirecting = ref(false)
  const showPaymentElement = ref(false)

  let disposed = false
  let stripeInstance: Stripe | null = null
  let elementsInstance: StripeElements | null = null
  let redirectTimer: ReturnType<typeof setTimeout> | null = null

  onMounted(async () => {
    const orderId = typeof route.query.order_id === 'string' ? route.query.order_id : ''
    const method = String(route.query.method || '')
    const resumeToken = typeof route.query.resume_token === 'string' ? route.query.resume_token : undefined
    // client_secret 只从本浏览器下单时写入的恢复快照读取，且快照订单必须与 URL 订单一致：
    // 不信任 URL 中的 client_secret，避免页面展示的订单与实际收款的 PaymentIntent 被拼接错绑。
    const restored =
      typeof window !== 'undefined'
        ? readPaymentRecoverySnapshot(window.localStorage.getItem(PAYMENT_RECOVERY_STORAGE_KEY), {
            resumeToken,
          })
        : null
    const clientSecret = orderId && restored?.orderId === orderId ? restored.clientSecret : ''

    if (!orderId || !clientSecret) {
      loading.value = false
      initError.value = t('payment.stripeMissingParams')
      return
    }

    try {
      currency.value = normalizePaymentCurrency(restored?.currency)
      const res = await paymentAPI.getOrder(orderId)
      order.value = res.data
      if (res.data.currency) {
        currency.value = normalizePaymentCurrency(res.data.currency)
      }

      await paymentStore.fetchConfig()
      const publishableKey = paymentStore.config?.stripe_publishable_key
      if (!publishableKey) {
        initError.value = t('payment.stripeNotConfigured')
        return
      }

      const { loadStripe } = await import('@stripe/stripe-js/pure')
      const stripe = await loadStripe(publishableKey)
      if (disposed) return
      if (!stripe) {
        initError.value = t('payment.stripeLoadFailed')
        return
      }

      stripeInstance = stripe
      loading.value = false

      // 指定方式直接确认，无需渲染完整 Payment Element
      if (method === 'alipay') {
        await confirmAlipay(stripe, clientSecret, orderId)
      } else if (method === 'wechat_pay') {
        await confirmWechatPay(stripe, clientSecret)
      } else {
        // 未指定方式时渲染完整 Payment Element
        showPaymentElement.value = true
        await nextTick()
        mountPaymentElement(stripe, clientSecret)
      }
    } catch (err: unknown) {
      initError.value = extractI18nErrorMessage(err, t, 'payment.errors', t('payment.stripeLoadFailed'))
    } finally {
      loading.value = false
    }
  })

  const localeCode = computed(() => {
    const raw = i18n.locale as unknown
    if (typeof raw === 'string') return raw
    if (raw && typeof raw === 'object' && 'value' in raw) {
      return String((raw as { value?: string }).value || '')
    }
    return undefined
  })

  function formatGatewayAmount(value: number): string {
    return formatPaymentAmount(value, currency.value, localeCode.value)
  }

  async function confirmAlipay(stripe: Stripe, clientSecret: string, orderId: string) {
    redirecting.value = true
    const returnUrl = window.location.origin + '/payment/result?order_id=' + orderId + '&status=success'
    const { error } = await stripe.confirmAlipayPayment(clientSecret, { return_url: returnUrl })
    if (error) {
      redirecting.value = false
      stripeError.value = error.message || t('payment.result.failed')
    }
    // 无错误时 Stripe 会自动跳转
  }

  async function confirmWechatPay(stripe: Stripe, clientSecret: string) {
    const { paymentIntent, error } = await (
      stripe as Stripe & {
        confirmWechatPayPayment: (
          cs: string,
          opts: Record<string, unknown>,
        ) => Promise<{
          paymentIntent?: {
            status: string
            next_action?: { wechat_pay_display_qr_code?: { image_data_url?: string } }
          }
          error?: { message?: string }
        }>
      }
    ).confirmWechatPayPayment(clientSecret, {
      payment_method_options: { wechat_pay: { client: isMobileDevice() ? 'mobile_web' : 'web' } },
    })

    if (error) {
      stripeError.value = error.message || t('payment.result.failed')
      return
    }

    // 从 next_action 中提取二维码
    const qrData = paymentIntent?.next_action?.wechat_pay_display_qr_code?.image_data_url
    if (qrData) {
      wechatQrUrl.value = qrData
      // 轮询支付完成状态
      startPolling()
    } else if (paymentIntent?.status === 'succeeded') {
      stripeSuccess.value = true
      scheduleClose()
    } else {
      stripeError.value = t('payment.result.failed')
    }
  }

  function mountPaymentElement(stripe: Stripe, clientSecret: string) {
    if (disposed) return
    const isDark = document.documentElement.classList.contains('dark')
    const elements = stripe.elements({
      clientSecret,
      appearance: { theme: isDark ? 'night' : 'stripe', variables: { borderRadius: '8px' } },
    })
    elementsInstance = elements
    const paymentElement = elements.create('payment', {
      layout: 'tabs',
      paymentMethodOrder: ['alipay', 'wechat_pay', 'card', 'link'],
    } as Record<string, unknown>)
    paymentElement.mount('#stripe-payment-element')
    paymentElement.on('ready', () => {
      stripeReady.value = true
    })
  }

  async function handleGenericPay() {
    if (!stripeInstance || !elementsInstance || stripeSubmitting.value) return
    stripeSubmitting.value = true
    stripeError.value = ''
    try {
      const { error } = await stripeInstance.confirmPayment({
        elements: elementsInstance,
        confirmParams: {
          return_url:
            window.location.origin + '/payment/result?order_id=' + route.query.order_id + '&status=success',
        },
        redirect: 'if_required',
      })
      if (error) {
        stripeError.value = error.message || t('payment.result.failed')
      } else {
        stripeSuccess.value = true
        scheduleClose()
      }
    } catch (err: unknown) {
      stripeError.value = extractI18nErrorMessage(err, t, 'payment.errors', t('payment.result.failed'))
    } finally {
      stripeSubmitting.value = false
    }
  }

  let pollTimer: ReturnType<typeof setInterval> | null = null

  function startPolling() {
    const orderId = typeof route.query.order_id === 'string' ? route.query.order_id : ''
    if (!orderId || disposed || pollTimer) return
    let polling = false
    pollTimer = setInterval(async () => {
      if (polling) return
      polling = true
      const o = await paymentStore.pollOrderStatus(orderId).finally(() => {
        polling = false
      })
      if (!o || disposed) return
      if (o.status === 'COMPLETED' || o.status === 'PAID') {
        if (pollTimer) {
          clearInterval(pollTimer)
          pollTimer = null
        }
        stripeSuccess.value = true
        wechatQrUrl.value = ''
        scheduleClose()
      }
    }, 3000)
  }

  function scheduleClose() {
    if (disposed || redirectTimer) return
    if (window.opener) {
      redirectTimer = setTimeout(() => {
        window.close()
      }, 2000)
    } else {
      redirectTimer = setTimeout(() => {
        router.push({
          path: '/payment/result',
          query: { order_id: String(route.query.order_id || ''), status: 'success' },
        })
      }, 2000)
    }
  }

  onUnmounted(() => {
    disposed = true
    if (redirectTimer) clearTimeout(redirectTimer)
    if (pollTimer) clearInterval(pollTimer)
  })

  const $ = ui.bindings({
    isPopup,
    AppLayout,
    loading,
    t,
    initError,
    router,
    formatGatewayAmount,
    order,
    wechatQrUrl,
    redirecting,
    stripeSuccess,
    stripeError,
    stripeSubmitting,
    stripeReady,
    handleGenericPay,
    showPaymentElement,
  })
  return () => (
    <ui.Dynamic
      {...ui.props({
        is: $.isPopup ? 'div' : $.AppLayout,
        className: $.isPopup ? 'views-user-stripe-payment-view__component' : '',
      })}
    >
      {
        <div
          {...ui.dom({
            className: [
              'views-user-stripe-payment-view__panel',
              $.isPopup ? 'views-user-stripe-payment-view__panel-21' : '',
            ],
          })}
        >
          {$.loading ? (
            <LoadingState {...ui.props({ variant: 'page' })} />
          ) : $.initError ? (
            <div className="views-user-stripe-payment-view__panel-4 card">
              {
                <div className="views-user-stripe-payment-view__panel-5">
                  {
                    <Icon
                      {...ui.props({
                        name: 'exclamationCircle',
                        size: 'xl',
                        className: 'views-user-stripe-payment-view__icon',
                      })}
                    />
                  }
                </div>
              }
              {
                <h3 className="views-user-stripe-payment-view__heading">
                  {ui.text($.t('payment.stripeLoadFailed'))}
                </h3>
              }
              {<p className="views-user-stripe-payment-view__description">{ui.text($.initError)}</p>}
              {
                <LiquidButton
                  {...ui.props({
                    className: 'views-user-stripe-payment-view__action btn btn-primary',
                    onClick: () => {
                      $.router.push('/purchase')
                    },
                  })}
                >
                  {ui.text($.t('payment.result.backToRecharge'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <>
              {$.order ? (
                <div className="views-user-stripe-payment-view__panel-6 card">
                  {
                    <div className="views-user-stripe-payment-view__panel-7">
                      {
                        <p className="views-user-stripe-payment-view__description-2">
                          {ui.text($.t('payment.actualPay'))}
                        </p>
                      }
                      {
                        <p className="views-user-stripe-payment-view__description-3">
                          {ui.text($.formatGatewayAmount($.order.pay_amount))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.wechatQrUrl ? (
                <>
                  {
                    <div className="views-user-stripe-payment-view__panel-8 card-body card">
                      {
                        <div className="views-user-stripe-payment-view__panel-9">
                          {
                            <p className="views-user-stripe-payment-view__heading">
                              {ui.text($.t('payment.qr.scanWxpay'))}
                            </p>
                          }
                          {
                            <div className="views-user-stripe-payment-view__panel-10">
                              {
                                <img
                                  {...ui.dom({
                                    src: $.wechatQrUrl,
                                    alt: $.t('payment.qr.scanWxpay'),
                                    className: 'views-user-stripe-payment-view__image',
                                  })}
                                />
                              }
                              {
                                <div className="views-user-stripe-payment-view__panel-11">
                                  {
                                    <span className="views-user-stripe-payment-view__text">
                                      {
                                        <svg
                                          className="views-user-stripe-payment-view__icon-2"
                                          viewBox="0 0 24 24"
                                          fill="currentColor"
                                        >
                                          {
                                            <path d="M8.691 2.188C3.891 2.188 0 5.476 0 9.53c0 2.212 1.17 4.203 3.002 5.55a.59.59 0 0 1 .213.665l-.39 1.48c-.019.07-.048.141-.048.213 0 .163.13.295.29.295a.326.326 0 0 0 .167-.054l1.903-1.114a.864.864 0 0 1 .717-.098 10.16 10.16 0 0 0 2.837.403c.276 0 .543-.027.811-.05-.857-2.578.157-4.972 1.932-6.446 1.703-1.415 3.882-1.98 5.853-1.838-.576-3.583-4.196-6.348-8.596-6.348zM5.785 5.991c.642 0 1.162.529 1.162 1.18a1.17 1.17 0 0 1-1.162 1.178A1.17 1.17 0 0 1 4.623 7.17c0-.651.52-1.18 1.162-1.18zm5.813 0c.642 0 1.162.529 1.162 1.18a1.17 1.17 0 0 1-1.162 1.178 1.17 1.17 0 0 1-1.162-1.178c0-.651.52-1.18 1.162-1.18zm3.636 4.35c-2.084 0-3.993.672-5.363 1.844-1.188.982-2.004 2.308-2.004 3.862 0 1.207.546 2.355 1.483 3.285.114.113.238.213.358.321l-.105.42c-.021.084-.042.17-.042.253 0 .168.126.258.282.258.065 0 .126-.025.18-.058l1.27-.765a.69.69 0 0 1 .58-.086c.96.282 1.99.437 3.043.437 2.633 0 5.03-.972 6.4-2.5.782-.87 1.258-1.901 1.258-3.006 0-3.328-3.325-6.006-7.34-6.006zm-3.21 3.09c.52 0 .94.429.94.957a.949.949 0 0 1-.94.955.949.949 0 0 1-.94-.955c0-.528.42-.957.94-.957zm4.739 0c.52 0 .94.429.94.957a.949.949 0 0 1-.94.955.949.949 0 0 1-.94-.955c0-.528.42-.957.94-.957z" />
                                          }
                                        </svg>
                                      }
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <p className="views-user-stripe-payment-view__description-4">
                              {ui.text($.t('payment.qr.scanWxpayHint'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div className="views-user-stripe-payment-view__panel-12 card">
                      {
                        <p className="views-user-stripe-payment-view__description-5">
                          {ui.text($.t('payment.qr.waitingPayment'))}
                        </p>
                      }
                    </div>
                  }
                </>
              ) : $.redirecting ? (
                <div className="views-user-stripe-payment-view__panel-8 card-body card">
                  {
                    <div className="views-user-stripe-payment-view__panel-13">
                      {<div className="views-user-stripe-payment-view__panel-14" />}
                      {
                        <p className="views-user-stripe-payment-view__description-5">
                          {ui.text($.t('payment.qr.payInNewWindowHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : $.stripeSuccess ? (
                <div className="views-user-stripe-payment-view__panel-15 card-body card">
                  {
                    <div className="views-user-stripe-payment-view__panel-16">
                      {
                        <div className="views-user-stripe-payment-view__panel-17">
                          {
                            <Icon
                              {...ui.props({
                                name: 'check',
                                size: 'lg',
                                className: 'views-user-stripe-payment-view__icon-3',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <p className="views-user-stripe-payment-view__description-6">
                          {ui.text($.t('payment.result.success'))}
                        </p>
                      }
                      {
                        <p className="views-user-stripe-payment-view__description-5">
                          {ui.text($.t('payment.stripeSuccessProcessing'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : $.showPaymentElement ? (
                <>
                  {
                    <div className="views-user-stripe-payment-view__panel-8 card-body card">
                      {
                        <div
                          id="stripe-payment-element"
                          className="views-user-stripe-payment-view__panel-18"
                        />
                      }
                      {$.stripeError ? (
                        <p className="views-user-stripe-payment-view__description-7">
                          {ui.text($.stripeError)}
                        </p>
                      ) : null}
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'ghost',
                            className: 'views-user-stripe-payment-view__action-2 btn btn-stripe',
                            disabled: $.stripeSubmitting || !$.stripeReady,
                            onClick: $.handleGenericPay,
                          })}
                        >
                          {$.stripeSubmitting ? (
                            <span className="views-user-stripe-payment-view__text-2">
                              {<span className="views-user-stripe-payment-view__text-3" />}{' '}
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
                    <div className="views-user-stripe-payment-view__panel-19">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            className: 'btn btn-secondary',
                            onClick: () => {
                              $.router.push('/purchase')
                            },
                          })}
                        >
                          {ui.text($.t('payment.result.backToRecharge'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </>
              ) : null}
              {$.stripeError && !$.showPaymentElement ? (
                <div className="views-user-stripe-payment-view__panel-20 card">
                  {<p className="views-user-stripe-payment-view__description-8">{ui.text($.stripeError)}</p>}
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        className: 'views-user-stripe-payment-view__action-3 btn btn-secondary',
                        onClick: () => {
                          $.router.push('/purchase')
                        },
                      })}
                    >
                      {ui.text($.t('payment.result.backToRecharge'))}
                    </LiquidButton>
                  }
                </div>
              ) : null}
            </>
          )}
        </div>
      }
    </ui.Dynamic>
  )
})
