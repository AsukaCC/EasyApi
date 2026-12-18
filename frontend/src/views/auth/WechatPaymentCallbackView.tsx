import { LiquidButton } from '@/components/liquid'
import { computed, onMounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import { useAppStore } from '@/stores'

import * as ui from '@/ui/view'

export default ui.view('WechatPaymentCallbackView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const route = useRoute()
  const router = useRouter()
  const appStore = useAppStore()

  const errorMessage = ref('')

  watch(errorMessage, (message) => {
    if (message) {
      appStore.showError(message)
    }
  })

  const callbackProcessingText = computed(() => t('auth.wechatPayment.callbackProcessing'))
  const callbackTitleText = computed(() => t('auth.wechatPayment.callbackTitle'))
  const backToPaymentText = computed(() => t('auth.wechatPayment.backToPayment'))

  function readQueryString(key: string): string {
    const value = route.query[key]
    if (Array.isArray(value)) {
      return typeof value[0] === 'string' ? value[0] : ''
    }
    return typeof value === 'string' ? value : ''
  }

  function parseFragmentParams(): URLSearchParams {
    const raw = typeof window !== 'undefined' ? window.location.hash : ''
    const hash = raw.startsWith('#') ? raw.slice(1) : raw
    return new URLSearchParams(hash)
  }

  function normalizeRedirectPath(path: string | null | undefined): string {
    const value = (path || '').trim()
    if (!value) return '/purchase'
    if (!value.startsWith('/')) return '/purchase'
    if (value.startsWith('//') || value.includes('://')) return '/purchase'
    if (value === '/payment') return '/purchase'
    if (value.startsWith('/payment?')) return '/purchase' + value.slice('/payment'.length)
    return value
  }

  function appendQueryParam(query: Record<string, string>, key: string, value: string) {
    if (value) {
      query[key] = value
    }
  }

  function goBackToPayment() {
    void router.replace('/purchase')
  }

  onMounted(async () => {
    const fragment = parseFragmentParams()
    const readParam = (key: string) => fragment.get(key) || readQueryString(key)

    const error = readParam('error') || readParam('err_msg') || readParam('errmsg')
    const errorDescription = readParam('error_description') || readParam('message')

    if (error) {
      errorMessage.value = errorDescription || error
      return
    }

    const resumeToken = readParam('wechat_resume_token')
    const openid = readParam('openid')
    const state = readParam('state')
    const scope = readParam('scope')
    const paymentType = readParam('payment_type')
    const amount = readParam('amount')
    const orderType = readParam('order_type')
    const planId = readParam('plan_id')
    const redirectURL = new URL(normalizeRedirectPath(readParam('redirect')), window.location.origin)

    if (!resumeToken && !openid) {
      errorMessage.value = t('auth.wechatPayment.callbackMissingResumeToken')
      return
    }

    const query: Record<string, string> = {
      ...Object.fromEntries(redirectURL.searchParams.entries()),
      wechat_resume: '1',
    }

    if (resumeToken) {
      query.wechat_resume_token = resumeToken
    } else {
      query.openid = openid
      appendQueryParam(query, 'state', state)
      appendQueryParam(query, 'scope', scope)
      appendQueryParam(query, 'payment_type', paymentType)
      appendQueryParam(query, 'amount', amount)
      appendQueryParam(query, 'order_type', orderType)
      appendQueryParam(query, 'plan_id', planId)
    }

    await router.replace({
      path: redirectURL.pathname,
      query,
    })
  })

  const $ = ui.bindings({
    callbackTitleText,
    errorMessage,
    callbackProcessingText,
    goBackToPayment,
    backToPaymentText,
  })
  return () => (
    <div className="views-auth-wechat-payment-callback-view__panel">
      {
        <div className="views-auth-wechat-payment-callback-view__panel-2">
          {
            <div className="views-auth-wechat-payment-callback-view__panel-3 card-body card">
              {
                <h1 className="views-auth-wechat-payment-callback-view__heading">
                  {ui.text($.callbackTitleText)}
                </h1>
              }
              {
                <p className="views-auth-wechat-payment-callback-view__description">
                  {ui.text($.errorMessage || $.callbackProcessingText)}
                </p>
              }
              {!$.errorMessage ? (
                <div className="views-auth-wechat-payment-callback-view__panel-4">
                  {<div className="views-auth-wechat-payment-callback-view__panel-5" />}
                </div>
              ) : (
                <div className="views-auth-wechat-payment-callback-view__panel-6">
                  {
                    <p className="views-auth-wechat-payment-callback-view__description-2">
                      {ui.text($.errorMessage)}
                    </p>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        className: 'views-auth-wechat-payment-callback-view__action btn btn-primary',
                        type: 'button',
                        onClick: $.goBackToPayment,
                      })}
                    >
                      {ui.text($.backToPaymentText)}
                    </LiquidButton>
                  }
                </div>
              )}
            </div>
          }
        </div>
      }
    </div>
  )
})
