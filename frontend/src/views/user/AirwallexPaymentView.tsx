import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { onMounted, onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import {
  PAYMENT_RECOVERY_STORAGE_KEY,
  readPaymentRecoverySnapshot,
  type PaymentRecoverySnapshot,
} from '@/components/payment/paymentFlow'

import * as ui from '@/ui/view'

export default ui.view('AirwallexPaymentView', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const route = useRoute()
  const router = useRouter()

  const loading = ref(true)
  const errorMessage = ref('')
  let disposed = false
  onUnmounted(() => {
    disposed = true
  })

  function queryString(key: string): string {
    const value = route.query[key]
    if (Array.isArray(value)) return value[0] || ''
    return typeof value === 'string' ? value : ''
  }

  function buildSuccessUrl(snapshot: PaymentRecoverySnapshot): string {
    const url = new URL('/payment/result', window.location.origin)
    const orderId = queryString('order_id')
    const outTradeNo = queryString('out_trade_no')
    const resumeToken = queryString('resume_token')

    if (orderId || snapshot.orderId) url.searchParams.set('order_id', orderId || snapshot.orderId)
    if (outTradeNo || snapshot.outTradeNo)
      url.searchParams.set('out_trade_no', outTradeNo || snapshot.outTradeNo)
    if (resumeToken || snapshot.resumeToken)
      url.searchParams.set('resume_token', resumeToken || snapshot.resumeToken)
    return url.toString()
  }

  function restoreAirwallexSnapshot(): PaymentRecoverySnapshot | null {
    if (typeof window === 'undefined') {
      return null
    }

    const orderId = queryString('order_id')
    const outTradeNo = queryString('out_trade_no')
    const resumeToken = queryString('resume_token')
    const snapshot = readPaymentRecoverySnapshot(
      window.localStorage.getItem(PAYMENT_RECOVERY_STORAGE_KEY),
      resumeToken ? { resumeToken } : {},
    )

    if (!snapshot || snapshot.paymentType !== 'airwallex') {
      return null
    }
    if (orderId && snapshot.orderId !== orderId) {
      return null
    }
    if (outTradeNo && snapshot.outTradeNo !== outTradeNo) {
      return null
    }
    if (!snapshot.intentId || !snapshot.clientSecret) {
      return null
    }
    return snapshot
  }

  onMounted(async () => {
    const snapshot = restoreAirwallexSnapshot()
    const checkoutLocale = locale.value.toLowerCase().startsWith('zh') ? 'zh' : 'en'

    if (!snapshot) {
      loading.value = false
      errorMessage.value = t('payment.airwallexMissingParams')
      return
    }

    try {
      const airwallex = await import('@airwallex/components-sdk')
      if (disposed) return
      const result = await airwallex.init({
        env: snapshot.paymentEnv === 'prod' ? 'prod' : 'demo',
        enabledElements: ['payments'],
        locale: checkoutLocale,
      })

      if (disposed) return
      loading.value = false
      const checkoutOptions = {
        intent_id: snapshot.intentId,
        client_secret: snapshot.clientSecret,
        currency: snapshot.currency || 'CNY',
        country_code: snapshot.countryCode || 'CN',
        successUrl: buildSuccessUrl(snapshot),
      }
      if (!result.payments) {
        throw new Error(t('payment.airwallexLoadFailed'))
      }
      const redirectResult = result.payments.redirectToCheckout(checkoutOptions)

      if (typeof redirectResult === 'string' && redirectResult) {
        window.location.assign(redirectResult)
      }
    } catch (err: unknown) {
      loading.value = false
      errorMessage.value =
        err instanceof Error && err.message ? err.message : t('payment.airwallexLoadFailed')
    }
  })

  const $ = ui.bindings({ loading, t, errorMessage, router })
  return () => (
    <AppLayout>
      {
        <div className="views-user-airwallex-payment-view__panel">
          {$.loading ? (
            <LoadingState {...ui.props({ variant: 'page' })} />
          ) : $.errorMessage ? (
            <div className="views-user-airwallex-payment-view__panel-4 card">
              {
                <div className="views-user-airwallex-payment-view__panel-5">
                  {
                    <Icon
                      {...ui.props({
                        name: 'exclamationCircle',
                        size: 'xl',
                        className: 'views-user-airwallex-payment-view__icon',
                      })}
                    />
                  }
                </div>
              }
              {
                <h3 className="views-user-airwallex-payment-view__heading">
                  {ui.text($.t('payment.airwallexLoadFailed'))}
                </h3>
              }
              {<p className="views-user-airwallex-payment-view__description">{ui.text($.errorMessage)}</p>}
              {
                <LiquidButton
                  {...ui.props({
                    className: 'views-user-airwallex-payment-view__action btn btn-primary',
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
            <div className="views-user-airwallex-payment-view__panel-6 card-body card">
              {
                <div className="views-user-airwallex-payment-view__panel-7">
                  {<div className="views-user-airwallex-payment-view__panel-8" />}
                  {
                    <p className="views-user-airwallex-payment-view__description-2">
                      {ui.text($.t('payment.qr.payInNewWindowHint'))}
                    </p>
                  }
                </div>
              }
            </div>
          )}
        </div>
      }
    </AppLayout>
  )
})
