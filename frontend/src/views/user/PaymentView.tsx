import { LiquidButton, LiquidCard, buttonVariants } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, computed, onMounted, onBeforeUnmount, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import { RouterLink, useRoute, useRouter } from '@/router/navigation'
import { useAuthStore } from '@/stores/auth'
import { usePaymentStore } from '@/stores/payment'
import { useAppStore } from '@/stores'
import { paymentAPI } from '@/api/payment'
import { extractApiErrorMessage, extractI18nErrorMessage } from '@/utils/apiError'
import { isMobileDevice } from '@/utils/device'
import type { CheckoutInfoResponse, CreateOrderResult, OrderType } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import BaseDialog from '@/components/common/BaseDialog'
import AmountInput from '@/components/payment/AmountInput'
import PaymentMethodSelector from '@/components/payment/PaymentMethodSelector'
import { METHOD_ORDER, getPaymentPopupFeatures } from '@/components/payment/providerConfig'
import {
  PAYMENT_RECOVERY_STORAGE_KEY,
  buildCreateOrderPayload,
  clearPaymentRecoverySnapshot,
  decidePaymentLaunch,
  getVisibleMethods,
  normalizeVisibleMethod,
  readPaymentRecoverySnapshot,
  type PaymentRecoverySnapshot,
  writePaymentRecoverySnapshot,
} from '@/components/payment/paymentFlow'
import PaymentStatusPanel from '@/components/payment/PaymentStatusPanel'
import Icon from '@/components/icons/Icon'
import { normalizePaymentCurrency } from '@/components/payment/currency'
import { rechargeBonusPointsForAmount } from '@/components/payment/rechargeBonus'
import type { PaymentMethodOption } from '@/components/payment/PaymentMethodSelector'
import { formatCNY, formatPoints } from '@/utils/format'
import { buildPaymentErrorToastMessage, describePaymentScenarioError } from './paymentUx'
import { hasWechatResumeQuery, parseWechatResumeRoute, stripWechatResumeQuery } from './paymentWechatResume'
import './PaymentView.css'

import * as ui from '@/ui/view'

export default ui.view(
  'PaymentView',
  ['embedded'],
  [],
  [],
  (ctx) => {
    const i18n = useI18n()
    const { t } = i18n
    const route = useRoute()
    const router = useRouter()
    const authStore = useAuthStore()
    const paymentStore = usePaymentStore()
    const appStore = useAppStore()

    const user = computed(() => authStore.user)
    const checkoutStatus = ref<'loading' | 'unavailable' | 'error' | 'ready'>('loading')
    const checkoutPending = ref(false)
    let disposed = false
    onBeforeUnmount(() => { disposed = true })
    const submitting = ref(false)
    const errorMessage = ref('')
    const errorHintMessage = ref('')
    const amount = ref<number | null>(null)
    const selectedMethod = ref('')
    const previewImage = ref('')
    const showRechargeDialog = ref(false)

    const paymentPhase = ref<'select' | 'paying'>('select')

    interface CreateOrderOptions {
      openid?: string
      wechatResumeToken?: string
      paymentType?: string
      isResume?: boolean
      mobileQrFallbackAttempted?: boolean
    }

    interface WeixinJSBridgeLike {
      invoke(
        action: string,
        payload: Record<string, unknown>,
        callback: (result: Record<string, unknown>) => void,
      ): void
    }

    function emptyPaymentState(): PaymentRecoverySnapshot {
      return {
        orderId: '',
        amount: 0,
        qrCode: '',
        expiresAt: '',
        paymentType: '',
        payUrl: '',
        outTradeNo: '',
        clientSecret: '',
        intentId: '',
        currency: '',
        countryCode: '',
        paymentEnv: '',
        payAmount: 0,
        orderType: '',
        paymentMode: '',
        resumeToken: '',
        alipayMobilePrecreateDeepLink: false,
        createdAt: 0,
      }
    }

    function getWeixinJSBridge(): WeixinJSBridgeLike | undefined {
      return (window as Window & { WeixinJSBridge?: WeixinJSBridgeLike }).WeixinJSBridge
    }

    function waitForWeixinJSBridge(timeoutMs = 4000): Promise<WeixinJSBridgeLike | null> {
      const existing = getWeixinJSBridge()
      if (existing) return Promise.resolve(existing)

      return new Promise((resolve) => {
        let settled = false
        const finish = (bridge: WeixinJSBridgeLike | null) => {
          if (settled) return
          settled = true
          document.removeEventListener('WeixinJSBridgeReady', handleReady)
          document.removeEventListener('onWeixinJSBridgeReady', handleReady)
          window.clearTimeout(timer)
          resolve(bridge)
        }
        const handleReady = () => finish(getWeixinJSBridge() ?? null)
        const timer = window.setTimeout(() => finish(getWeixinJSBridge() ?? null), timeoutMs)
        document.addEventListener('WeixinJSBridgeReady', handleReady, false)
        document.addEventListener('onWeixinJSBridgeReady', handleReady, false)
      })
    }

    async function invokeWechatJsapiPayment(
      payload: Record<string, unknown>,
    ): Promise<Record<string, unknown>> {
      const bridge = await waitForWeixinJSBridge()
      if (!bridge) {
        throw new Error('WECHAT_JSAPI_UNAVAILABLE')
      }
      return new Promise((resolve) => {
        bridge.invoke('getBrandWCPayRequest', payload, (result) => resolve(result || {}))
      })
    }

    const paymentState = ref<PaymentRecoverySnapshot>(emptyPaymentState())

    function persistRecoverySnapshot(snapshot: PaymentRecoverySnapshot) {
      if (typeof window === 'undefined' || !snapshot.orderId) return
      writePaymentRecoverySnapshot(window.localStorage, snapshot, PAYMENT_RECOVERY_STORAGE_KEY)
    }

    function removeRecoverySnapshot() {
      if (typeof window === 'undefined') return
      clearPaymentRecoverySnapshot(window.localStorage, PAYMENT_RECOVERY_STORAGE_KEY)
    }

    function resetPayment() {
      paymentPhase.value = 'select'
      paymentState.value = emptyPaymentState()
      removeRecoverySnapshot()
    }

    async function redirectToPaymentResult(state: PaymentRecoverySnapshot): Promise<void> {
      const query: Record<string, string | undefined> = {}
      if (state.orderId) {
        query.order_id = state.orderId
      }
      if (state.outTradeNo) {
        query.out_trade_no = state.outTradeNo
      }
      if (state.resumeToken) {
        query.resume_token = state.resumeToken
      }
      await router.push({
        path: '/payment/result',
        query,
      })
    }

    function buildWechatOAuthAuthorizeUrl(
      authorizeUrl: string,
      context: { paymentType: string; orderType: OrderType; orderAmount: number },
    ): string {
      const normalizedUrl = authorizeUrl.trim()
      if (!normalizedUrl || typeof window === 'undefined') {
        return normalizedUrl
      }

      try {
        const targetUrl = new URL(normalizedUrl, window.location.origin)
        const redirectPath = targetUrl.searchParams.get('redirect') || '/purchase'
        const redirectUrl = new URL(redirectPath, window.location.origin)
        const paymentType =
          normalizeVisibleMethod(context.paymentType) || context.paymentType.trim() || 'wxpay'

        redirectUrl.searchParams.set('payment_type', paymentType)
        redirectUrl.searchParams.set('order_type', context.orderType)

      redirectUrl.searchParams.delete('plan_id')

        if (context.orderAmount > 0) {
          redirectUrl.searchParams.set('amount', String(context.orderAmount))
        } else {
          redirectUrl.searchParams.delete('amount')
        }

        targetUrl.searchParams.set('redirect', `${redirectUrl.pathname}${redirectUrl.search}`)
        return targetUrl.toString()
      } catch {
        return normalizedUrl
      }
    }

    function onPaymentDone() {
      resetPayment()
    }

    async function onPaymentSuccess() {
      const completedPayment = { ...paymentState.value }
      removeRecoverySnapshot()
      authStore.refreshUser()
      await redirectToPaymentResult(completedPayment)
    }

    function onPaymentSettled() {
      removeRecoverySnapshot()
    }

    // All checkout data from single API call
    const checkout = ref<CheckoutInfoResponse>({
      methods: {},
      global_min: 0,
      global_max: 0,
      balance_disabled: false,
      balance_recharge_multiplier: 1,
      recharge_bonus_tiers: [],
      recharge_fee_rate: 0,
      help_text: '',
      help_image_url: '',
      stripe_publishable_key: '',
      wallet: {
        available_balance: 0,
        recharge_balance: 0,
        bonus_balance: 0,
        overdraft_amount: 0,
        frozen_recharge_balance: 0,
        frozen_bonus_balance: 0,
        total_balance: 0,
        next_expiring_bonus_amount: 0,
      },
    })

    const renderedHelpText = computed(() =>
      DOMPurify.sanitize(
        marked.parse(checkout.value.help_text || '', { async: false, gfm: true, breaks: false }),
      ),
    )

    const visibleMethods = computed(() =>
      Object.fromEntries(
        Object.entries(getVisibleMethods(checkout.value.methods)).filter(
          ([, limit]) => normalizePaymentCurrency(limit.currency) === 'CNY',
        ),
      ),
    )
    const enabledMethods = computed(() =>
      Object.keys(visibleMethods.value).filter(type => visibleMethods.value[type].available !== false),
    )
    const validAmount = computed(() => amount.value ?? 0)
    const rechargeBasePoints = computed(() => Math.max(validAmount.value, 0))
    const rechargeBonusPoints = computed(() =>
      rechargeBonusPointsForAmount(checkout.value.recharge_bonus_tiers, validAmount.value),
    )
    const rechargeCreditedPoints = computed(() => rechargeBasePoints.value + rechargeBonusPoints.value)

    // Check if an amount fits a method's [min, max]. 0 = no limit.
    function amountFitsMethod(amt: number, methodType: string): boolean {
      if (amt <= 0) return true
      const ml = visibleMethods.value[methodType]
      if (!ml) return false
      if (ml.single_min > 0 && amt < ml.single_min) return false
      if (ml.single_max > 0 && amt > ml.single_max) return false
      return true
    }

    // Visible methods decide the amount range shown to users.
    const globalMinAmount = computed(() => {
      const limits = Object.values(visibleMethods.value)
      if (limits.length === 0) return 0
      if (limits.some((limit) => limit.single_min <= 0)) return 0
      return Math.min(...limits.map((limit) => limit.single_min))
    })
    const globalMaxAmount = computed(() => {
      const limits = Object.values(visibleMethods.value)
      if (limits.length === 0) return 0
      if (limits.some((limit) => limit.single_max <= 0)) return 0
      return Math.max(...limits.map((limit) => limit.single_max))
    })

    // Selected method's limits (for validation and error messages)
    const selectedLimit = computed(() => visibleMethods.value[selectedMethod.value])
    const selectedCurrency = computed(() => normalizePaymentCurrency(selectedLimit.value?.currency))
    const localeCode = computed(() => {
      const raw = i18n.locale as unknown
      if (typeof raw === 'string') return raw
      if (raw && typeof raw === 'object' && 'value' in raw) {
        return String((raw as { value?: string }).value || '')
      }
      return undefined
    })

    function formatWalletAmount(value: number): string {
      return formatPoints(value, localeCode.value)
    }

    const methodOptions = computed<PaymentMethodOption[]>(() =>
      Object.keys(visibleMethods.value).map((type) => {
        const ml = visibleMethods.value[type]
        return {
          type,
          display_name: ml?.display_name,
          fee_rate: ml?.fee_rate ?? 0,
          available: ml?.available !== false && amountFitsMethod(validAmount.value, type),
        }
      }),
    )

    const feeRate = computed(() => checkout.value?.recharge_fee_rate ?? 0)
    const feeAmount = computed(() =>
      feeRate.value > 0 && validAmount.value > 0
        ? Math.ceil(((validAmount.value * feeRate.value) / 100) * 100) / 100
        : 0,
    )
    const totalAmount = computed(() =>
      feeRate.value > 0 && validAmount.value > 0
        ? Math.round((validAmount.value + feeAmount.value) * 100) / 100
        : validAmount.value,
    )

    const amountError = computed(() => {
      if (validAmount.value <= 0) return ''
      // No method can handle this amount
      if (!enabledMethods.value.some((m) => amountFitsMethod(validAmount.value, m))) {
        return t('payment.amountNoMethod')
      }
      // Selected method can't handle this amount (but others can)
      const ml = selectedLimit.value
      if (ml) {
        if (ml.single_min > 0 && validAmount.value < ml.single_min)
          return t('payment.amountTooLow', { min: formatCNY(ml.single_min, localeCode.value) })
        if (ml.single_max > 0 && validAmount.value > ml.single_max)
          return t('payment.amountTooHigh', { max: formatCNY(ml.single_max, localeCode.value) })
      }
      return ''
    })

    const canSubmit = computed(
      () =>
        checkoutStatus.value === 'ready' &&
        validAmount.value > 0 &&
        amountFitsMethod(validAmount.value, selectedMethod.value) &&
        selectedLimit.value?.available !== false,
    )

    // Auto-switch to first available method when current selection can't handle the amount
    watch(
      () => [validAmount.value, selectedMethod.value] as const,
      ([amt, method]) => {
        if (amt <= 0 || amountFitsMethod(amt, method)) return
        const available = enabledMethods.value.find((m) => amountFitsMethod(amt, m))
        if (available) selectedMethod.value = available
      },
    )

    function openRechargeDialog() {
      if (checkoutStatus.value !== 'ready') return
      errorMessage.value = ''
      errorHintMessage.value = ''
      showRechargeDialog.value = true
    }

    function closeRechargeDialog() {
      if (submitting.value) return
      showRechargeDialog.value = false
    }

    watch(paymentPhase, (phase) => {
      if (phase === 'paying') {
        showRechargeDialog.value = false
      }
    })

    async function handleSubmitRecharge() {
      if (!canSubmit.value || submitting.value) return
      await createOrder(validAmount.value)
    }

    async function createOrder(
      orderAmount: number,
      options: CreateOrderOptions = {},
    ) {
      submitting.value = true
      errorMessage.value = ''
      errorHintMessage.value = ''
      const orderType = 'balance'
      const requestType =
        normalizeVisibleMethod(options.paymentType || selectedMethod.value) ||
        options.paymentType ||
        selectedMethod.value
      try {
        const payload = buildCreateOrderPayload({
          amount: orderAmount,
          paymentType: requestType,
          orderType,
          origin: typeof window !== 'undefined' ? window.location.origin : '',
          isMobile: isMobileDevice(),
          isWechatBrowser:
            typeof window !== 'undefined' && /MicroMessenger/i.test(window.navigator.userAgent),
          forceQRCode: !!(
            checkout.value.alipay_force_qrcode && normalizeVisibleMethod(requestType) === 'alipay'
          ),
          mobilePrecreateDeepLink: checkout.value.alipay_mobile_precreate_deep_link === true,
        })
        if (options.openid) {
          payload.openid = options.openid
        }
        if (options.wechatResumeToken) {
          payload.wechat_resume_token = options.wechatResumeToken
        }

        const result = (await paymentStore.createOrder(payload)) as CreateOrderResult & {
          resume_token?: string
        }
        const openWindow = (url: string) => {
          const win = window.open(url, 'paymentPopup', getPaymentPopupFeatures())
          if (!win || win.closed) {
            window.location.href = url
          }
        }
        const visibleMethod = normalizeVisibleMethod(requestType) || requestType
        // When user clicks the dedicated Stripe button, leave method blank so the
        // landing page renders Stripe's full Payment Element (card/link/alipay/wxpay).
        const stripeMethod =
          visibleMethod === 'stripe' ? '' : visibleMethod === 'wxpay' ? 'wechat_pay' : 'alipay'
        const stripeRouteUrl =
          result.client_secret && visibleMethod !== 'airwallex'
            ? router.resolve({
                path: '/payment/stripe',
                query: {
                  order_id: String(result.order_id),
                  method: stripeMethod || undefined,
                  resume_token: result.resume_token || undefined,
                },
              }).href
            : ''
        const airwallexRouteUrl =
          result.client_secret && result.intent_id
            ? router.resolve({
                path: '/payment/airwallex',
                query: {
                  order_id: String(result.order_id),
                  out_trade_no: result.out_trade_no || undefined,
                  resume_token: result.resume_token || undefined,
                },
              }).href
            : ''
        const decision = decidePaymentLaunch(result, {
          visibleMethod,
          orderType,
          isMobile: isMobileDevice(),
          isWechatBrowser:
            typeof window !== 'undefined' && /MicroMessenger/i.test(window.navigator.userAgent),
          forceQRCode: !!(checkout.value.alipay_force_qrcode && visibleMethod === 'alipay'),
          mobilePrecreateDeepLink: checkout.value.alipay_mobile_precreate_deep_link === true,
          stripePopupUrl: stripeRouteUrl,
          stripeRouteUrl,
          airwallexRouteUrl,
        })

        if (decision.kind === 'wechat_oauth' && decision.oauth?.authorize_url) {
          window.location.href = buildWechatOAuthAuthorizeUrl(decision.oauth.authorize_url, {
            paymentType: visibleMethod,
            orderType,
            orderAmount,
          })
          return
        }

        if (decision.kind === 'unhandled') {
          applyScenarioError({ reason: 'UNHANDLED_PAYMENT_SCENARIO' }, visibleMethod)
          return
        }

        paymentState.value = decision.paymentState
        paymentPhase.value = 'paying'
        persistRecoverySnapshot(decision.recovery)

        if (decision.kind === 'stripe_popup') {
          openWindow(decision.paymentState.payUrl)
          return
        }
        if (decision.kind === 'stripe_route') {
          window.location.href = decision.paymentState.payUrl
          return
        }
        if (decision.kind === 'airwallex_route') {
          window.location.href = decision.paymentState.payUrl
          return
        }
        if (decision.kind === 'wechat_jsapi' && decision.jsapi) {
          try {
            const jsapiResult = await invokeWechatJsapiPayment(decision.jsapi as Record<string, unknown>)
            const errMsg = String(jsapiResult.err_msg || '').toLowerCase()
            if (errMsg.includes('cancel')) {
              appStore.showInfo(t('payment.qr.cancelled'))
              resetPayment()
            } else if (errMsg && !errMsg.includes('ok')) {
              resetPayment()
              const fallbackApplied = await attemptMobileQrFallback(
                { reason: 'WECHAT_JSAPI_FAILED', message: errMsg },
                {
                  orderAmount,
                  orderType,
                  paymentType: visibleMethod,
                  attempted: options.mobileQrFallbackAttempted === true,
                },
              )
              if (!fallbackApplied) {
                applyScenarioError({ reason: 'WECHAT_JSAPI_FAILED', message: errMsg }, visibleMethod)
              }
            } else {
              const resultState = { ...decision.paymentState }
              resetPayment()
              await redirectToPaymentResult(resultState)
            }
          } catch (err: unknown) {
            resetPayment()
            const fallbackApplied = await attemptMobileQrFallback(err, {
              orderAmount,
              orderType,
              paymentType: visibleMethod,
              attempted: options.mobileQrFallbackAttempted === true,
            })
            if (!fallbackApplied) {
              throw err
            }
          }
          return
        }
        if (decision.kind === 'redirect_waiting' && decision.paymentState.payUrl) {
          if (isMobileDevice()) {
            window.location.href = decision.paymentState.payUrl
            return
          }
          openWindow(decision.paymentState.payUrl)
        }
      } catch (err: unknown) {
        const apiErr = err as Record<string, unknown>
        if (apiErr.reason === 'TOO_MANY_PENDING') {
          const metadata = apiErr.metadata as Record<string, unknown> | undefined
          errorMessage.value = t('payment.errors.tooManyPending', { max: metadata?.max || '' })
          errorHintMessage.value = ''
        } else if (apiErr.reason === 'CANCEL_RATE_LIMITED') {
          errorMessage.value = t('payment.errors.cancelRateLimited')
          errorHintMessage.value = ''
        } else if (
          await attemptMobileQrFallback(err, {
            orderAmount,
            orderType,
            paymentType: requestType,
            attempted: options.mobileQrFallbackAttempted === true,
          })
        ) {
          return
        } else {
          const handled = applyScenarioError(
            err,
            normalizeVisibleMethod(options.paymentType || selectedMethod.value) || selectedMethod.value,
          )
          if (!handled) {
            errorMessage.value = extractI18nErrorMessage(
              err,
              t,
              'payment.errors',
              extractApiErrorMessage(err, t('payment.result.failed')),
            )
            errorHintMessage.value = ''
          }
          if (handled) {
            return
          }
        }
        appStore.showError(buildPaymentErrorToastMessage(errorMessage.value, errorHintMessage.value))
      } finally {
        submitting.value = false
      }
    }

    interface MobileQrFallbackContext {
      orderAmount: number
      orderType: OrderType
      paymentType: string
      attempted: boolean
    }

    function shouldFallbackToDesktopQr(err: unknown, paymentMethod: string, attempted: boolean): boolean {
      if (attempted || !isMobileDevice()) {
        return false
      }

      const normalizedMethod = normalizeVisibleMethod(paymentMethod) || paymentMethod
      const reason =
        typeof err === 'object' && err && 'reason' in err && typeof err.reason === 'string' ? err.reason : ''
      const message =
        err instanceof Error
          ? err.message
          : typeof err === 'object' && err && 'message' in err && typeof err.message === 'string'
            ? err.message
            : ''
      const normalizedMessage = message.toLowerCase()

      if (normalizedMethod === 'wxpay') {
        return (
          reason === 'WECHAT_H5_NOT_AUTHORIZED' ||
          reason === 'WECHAT_PAYMENT_MP_NOT_CONFIGURED' ||
          reason === 'WECHAT_JSAPI_FAILED' ||
          reason === 'PAYMENT_GATEWAY_ERROR' ||
          reason === 'UNHANDLED_PAYMENT_SCENARIO' ||
          normalizedMessage.includes('weixinjsbridge is unavailable') ||
          normalizedMessage.includes('wechat_jsapi_unavailable')
        )
      }

      if (normalizedMethod === 'alipay') {
        return reason === 'PAYMENT_GATEWAY_ERROR' || reason === 'UNHANDLED_PAYMENT_SCENARIO'
      }

      return false
    }

    async function attemptMobileQrFallback(err: unknown, context: MobileQrFallbackContext): Promise<boolean> {
      if (!shouldFallbackToDesktopQr(err, context.paymentType, context.attempted)) {
        return false
      }

      try {
        const visibleMethod = normalizeVisibleMethod(context.paymentType) || context.paymentType
        const payload = buildCreateOrderPayload({
          amount: context.orderAmount,
          paymentType: visibleMethod,
          orderType: context.orderType,
          origin: typeof window !== 'undefined' ? window.location.origin : '',
          isMobile: false,
          isWechatBrowser: false,
        })
        const result = (await paymentStore.createOrder(payload)) as CreateOrderResult & {
          resume_token?: string
        }
        const stripeMethod = visibleMethod === 'wxpay' ? 'wechat_pay' : 'alipay'
        const stripeRouteUrl = result.client_secret
          ? router.resolve({
              path: '/payment/stripe',
              query: {
                order_id: String(result.order_id),
                method: stripeMethod,
                resume_token: result.resume_token || undefined,
              },
            }).href
          : ''
        const decision = decidePaymentLaunch(result, {
          visibleMethod,
          orderType: context.orderType,
          isMobile: false,
          isWechatBrowser: false,
          stripePopupUrl: stripeRouteUrl,
          stripeRouteUrl,
        })

        if (decision.kind !== 'qr_waiting' || !decision.paymentState.qrCode) {
          return false
        }

        errorMessage.value = ''
        errorHintMessage.value = ''
        paymentState.value = decision.paymentState
        paymentPhase.value = 'paying'
        persistRecoverySnapshot(decision.recovery)
        appStore.showWarning(t('payment.errors.mobilePaymentFallbackToQr'))
        return true
      } catch {
        return false
      }
    }

    function applyScenarioError(err: unknown, paymentMethod: string): boolean {
      const descriptor = describePaymentScenarioError(err, {
        paymentMethod,
        isMobile: isMobileDevice(),
        isWechatBrowser: typeof window !== 'undefined' && /MicroMessenger/i.test(window.navigator.userAgent),
      })
      if (!descriptor) {
        errorMessage.value = ''
        errorHintMessage.value = ''
        return false
      }
      errorMessage.value = t(descriptor.messageKey)
      errorHintMessage.value = descriptor.hintKey ? t(descriptor.hintKey) : ''
      appStore.showError(buildPaymentErrorToastMessage(errorMessage.value, errorHintMessage.value))
      return true
    }

    async function resumeWechatPaymentFromQuery() {
      const resume = parseWechatResumeRoute(route.query, validAmount.value)
      if (!resume) {
        return
      }

      await router.replace({ path: route.path, query: stripWechatResumeQuery(route.query) })
      if (disposed || !enabledMethods.value.includes(resume.paymentType)) return

      if (resume.orderType === 'balance' && resume.orderAmount > 0) {
        selectedMethod.value = resume.paymentType
        amount.value = resume.orderAmount
      }

      if (resume.wechatResumeToken) {
        await createOrder(0, {
          wechatResumeToken: resume.wechatResumeToken,
          paymentType: resume.paymentType,
          isResume: true,
        })
        return
      }

      if (resume.orderAmount > 0 && resume.openid) {
        await createOrder(resume.orderAmount, {
          openid: resume.openid,
          paymentType: resume.paymentType,
          isResume: true,
        })
      }
    }

    function showUnavailable() {
      checkoutStatus.value = 'unavailable'
      // A later refresh should not submit an old payment callback.
      if (hasWechatResumeQuery(route.query)) {
        void router.replace({ path: route.path, query: stripWechatResumeQuery(route.query) })
      }
    }

    async function loadCheckout(refresh = false) {
      if (checkoutPending.value) return
      checkoutPending.value = true
      try {
        const settings = await appStore.fetchPublicSettings(refresh)
        if (disposed) return
        if (settings?.payment_enabled === false) return showUnavailable()

        const { data } = await paymentAPI.getCheckoutInfo()
        if (disposed) return
        checkout.value = data
        if (data.balance_disabled || !enabledMethods.value.length) return showUnavailable()
      } catch (err: unknown) {
        // The last channel may have been turned off since the public settings were loaded.
        if (disposed) return
        if (err && typeof err === 'object' && 'status' in err && err.status === 404) return showUnavailable()
        checkoutStatus.value = 'error'
        return
      } finally {
        checkoutPending.value = false
      }

      selectedMethod.value = METHOD_ORDER.find(type => enabledMethods.value.includes(type)) ?? enabledMethods.value[0]
      checkoutStatus.value = 'ready'
      try {
        if (typeof window !== 'undefined') {
          if (hasWechatResumeQuery(route.query)) {
            removeRecoverySnapshot()
          }
          const routeResumeToken =
            typeof route.query.resume_token === 'string'
              ? route.query.resume_token
              : typeof route.query.wechat_resume_token === 'string'
                ? route.query.wechat_resume_token
                : undefined
          const restored = readPaymentRecoverySnapshot(
            window.localStorage.getItem(PAYMENT_RECOVERY_STORAGE_KEY),
            { resumeToken: routeResumeToken },
          )
          if (restored) {
            paymentState.value = restored
            paymentPhase.value = 'paying'
            const restoredMethod =
              normalizeVisibleMethod(restored.paymentType) ||
              (visibleMethods.value[restored.paymentType] ? restored.paymentType : '')
            if (restoredMethod) {
              selectedMethod.value = restoredMethod
            }
          } else {
            removeRecoverySnapshot()
          }
        }
        await resumeWechatPaymentFromQuery()
      } catch (err: unknown) {
        appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
      }
    }

    onMounted(() => loadCheckout())

    const exposedHandle = ctx.expose({
      openRechargeDialog,
      checkout,
    })

    const $ = ui.bindings({
      AppLayout,
      checkoutStatus,
      checkoutPending,
      loadCheckout,
      paymentPhase,
      paymentState,
      selectedCurrency,
      onPaymentDone,
      onPaymentSuccess,
      onPaymentSettled,
      t,
      user,
      formatWalletAmount,
      checkout,
      openRechargeDialog,
      previewImage,
      renderedHelpText,
      showRechargeDialog,
      closeRechargeDialog,
      submitting,
      canSubmit,
      handleSubmitRecharge,
      formatCNY,
      totalAmount,
      localeCode,
      globalMinAmount,
      globalMaxAmount,
      amount,
      amountError,
      methodOptions,
      selectedMethod,
      validAmount,
      feeRate,
      feeAmount,
      formatPoints,
      rechargeBasePoints,
      rechargeBonusPoints,
      rechargeCreditedPoints,
      errorMessage,
      errorHintMessage,
    })
    return Object.assign(
      () => (
        <ui.Dynamic {...ui.props({ is: ctx.props.embedded ? 'div' : $.AppLayout })}>
          <div className={ctx.props.embedded ? 'page-stack' : $.checkoutStatus === 'ready'
            ? 'page-stack page-stack--narrow' : 'page-stack page-shell--wide flex-1'}>
            {$.checkoutStatus !== 'ready' ? (
              <LiquidCard glass={false} aria-busy={$.checkoutPending || undefined}
                className="page-panel flex-1 items-center justify-center gap-4 px-5 py-10 text-center">
                {$.checkoutStatus === 'loading' ? (
                  <LoadingState variant="section" />
                ) : (
                  <>
                    <span className="flex size-12 items-center justify-center rounded-2xl bg-primary/10 text-primary">
                      <Icon name={$.checkoutStatus === 'error' ? 'exclamationCircle' : 'creditCard'} size="lg" />
                    </span>
                    <div role="status" className="space-y-1.5">
                      <h2 className="text-base font-semibold">
                        {$.t($.checkoutStatus === 'error' ? 'payment.checkoutLoadFailed' : 'payment.notAvailable')}
                      </h2>
                      {$.checkoutStatus === 'unavailable' && (
                        <p className="text-sm text-muted-foreground">{$.t('payment.rechargeContact')}</p>
                      )}
                    </div>
                    <div className="flex flex-wrap justify-center gap-2">
                      <LiquidButton variant="outline" disabled={$.checkoutPending} onClick={() => void $.loadCheckout(true)}>
                        <Icon name="refresh" size="sm" className={$.checkoutPending ? 'animate-spin' : ''} />
                        {$.t($.checkoutStatus === 'error' ? 'common.retry' : 'common.refresh')}
                      </LiquidButton>
                      <RouterLink to="/orders" className={buttonVariants({ variant: 'default' })}>
                        <Icon name="document" size="sm" />{$.t('nav.myOrders')}
                      </RouterLink>
                    </div>
                  </>
                )}
              </LiquidCard>
            ) : $.paymentPhase === 'paying' ? (
              <PaymentStatusPanel
                {...ui.props({
                  orderId: $.paymentState.orderId,
                  amount: $.paymentState.amount,
                  payAmount: $.paymentState.payAmount,
                  qrCode: $.paymentState.qrCode,
                  expiresAt: $.paymentState.expiresAt,
                  paymentType: $.paymentState.paymentType,
                  payUrl: $.paymentState.payUrl,
                  orderType: $.paymentState.orderType,
                  currency: $.paymentState.currency || $.selectedCurrency,
                  outTradeNo: $.paymentState.outTradeNo,
                  mobileAlipayDeepLink: $.paymentState.alipayMobilePrecreateDeepLink,
                  onDone: $.onPaymentDone,
                  onSuccess: $.onPaymentSuccess,
                  onSettled: $.onPaymentSettled,
                })}
              />
            ) : (
              <>
                <LiquidCard glass={false} className="page-panel gap-4 p-4 sm:p-5">
                  <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
                    <div className="min-w-0">
                      <p className="text-sm text-muted-foreground">{$.t('payment.balanceDetails')}</p>
                      <p className="mt-1 truncate font-semibold">{$.user?.username || $.user?.email}</p>
                    </div>
                    <div className="flex flex-col gap-1 sm:items-end">
                      <span className="text-sm text-muted-foreground">{$.t('payment.wallet.availablePoints')}</span>
                      <strong className="text-2xl tabular-nums text-primary">
                        {$.formatWalletAmount($.checkout.wallet.available_balance - $.checkout.wallet.overdraft_amount)}
                      </strong>
                    </div>
                  </div>
                  {$.checkout.wallet.overdraft_amount > 0 && (
                    <div className="flex flex-wrap justify-between gap-2 border-t border-border pt-4 text-sm">
                      <span className="text-muted-foreground">{$.t('payment.overdraftAmount')}</span>
                      <strong className="tabular-nums text-warning">
                        {$.formatWalletAmount($.checkout.wallet.overdraft_amount)}
                      </strong>
                    </div>
                  )}
                </LiquidCard>
                <LiquidButton className="w-full" size="lg" onClick={$.openRechargeDialog}>
                  <Icon name="plus" size="sm" />{$.t('payment.rechargeNow')}
                </LiquidButton>
              </>
            )}
            {$.checkoutStatus === 'ready' && ($.checkout.help_text || $.checkout.help_image_url) && $.paymentPhase === 'select' ? (
              <LiquidCard glass={false} className="gap-3 p-4">
                {$.checkout.help_image_url && (
                  <LiquidButton variant="ghost" className="h-auto max-w-full self-start p-0"
                    onClick={() => { $.previewImage = $.checkout.help_image_url }}>
                    <img src={$.checkout.help_image_url} alt={$.t('payment.rechargeHelp')} className="max-h-56 max-w-full rounded-lg object-contain" />
                  </LiquidButton>
                )}
                {$.checkout.help_text && (
                  <div className="markdown-body max-w-full overflow-x-auto break-words"
                    dangerouslySetInnerHTML={{ __html: $.renderedHelpText }} />
                )}
              </LiquidCard>
            ) : null}
          </div>
          <BaseDialog show={$.showRechargeDialog} title={$.t('payment.rechargeDialogTitle')}
            width="normal" closeOnClickOutside onClose={$.closeRechargeDialog}
            slots={{
              footer: () => (
                <>
                  <LiquidButton variant="outline" type="button" disabled={$.submitting} onClick={$.closeRechargeDialog}>
                    {$.t('common.cancel')}
                  </LiquidButton>
                  <LiquidButton type="button" loading={$.submitting} loadingText={$.t('common.processing')} disabled={!$.canSubmit || $.submitting}
                    onClick={$.handleSubmitRecharge}>
                    {$.t('payment.createOrder')} {$.formatCNY($.totalAmount, $.localeCode)}
                  </LiquidButton>
                </>
              ),
            }}>
            <div className="recharge-dialog-form">
              <div className="recharge-dialog-form__account">
                <span className="recharge-dialog-form__account-label">{$.t('payment.rechargeAccount')}</span>
                <strong className="recharge-dialog-form__account-name">{$.user?.username || $.user?.email}</strong>
              </div>
              <div className="recharge-dialog-form__section">
                <p className="recharge-rate-preview" data-testid="recharge-points-conversion">
                  {$.t('payment.rechargeRatePreview', { currency: $.selectedCurrency })}
                </p>
                <AmountInput amounts={[10, 20, 50, 100, 200, 500, 1000, 2000, 5000]}
                  min={$.globalMinAmount} max={$.globalMaxAmount} modelValue={$.amount}
                  onUpdateModelValue={(value: number | null) => { $.amount = value }} />
                {$.amountError && <p className="recharge-error-text">{$.amountError}</p>}
              </div>
              <div className="recharge-dialog-form__section">
                <PaymentMethodSelector methods={$.methodOptions} selected={$.selectedMethod}
                  onSelect={(method: string) => { $.selectedMethod = method }} />
              </div>
              <div className="recharge-dialog-form__summary tabular-nums">
                <div className="recharge-summary-row">
                  <span className="recharge-summary-label">{$.t('payment.rechargePrincipal')}</span>
                  <span className="recharge-summary-val">{$.formatCNY($.validAmount, $.localeCode)}</span>
                </div>
                <div className="recharge-summary-row">
                  <span className="recharge-summary-label">{$.t('payment.fee')} ({$.feeRate}%)</span>
                  <span className="recharge-summary-val">{$.formatCNY($.feeAmount, $.localeCode)}</span>
                </div>
                {$.feeRate > 0 && (
                  <div className="recharge-summary-row recharge-summary-row--highlight">
                    <span className="recharge-summary-label">{$.t('payment.actualPay')}</span>
                    <span className="recharge-summary-val recharge-summary-val--pay">
                      {$.formatCNY($.totalAmount, $.localeCode)}
                    </span>
                  </div>
                )}
                <div className={$.feeRate > 0 ? 'recharge-summary-row' : 'recharge-summary-row recharge-summary-row--divider'}>
                  <span className="recharge-summary-label">{$.t('payment.basePoints')}</span>
                  <span className="recharge-summary-val">{$.formatPoints($.rechargeBasePoints, $.localeCode)}</span>
                </div>
                <div className="recharge-summary-row">
                  <span className="recharge-summary-label">{$.t('payment.bonusPoints')}</span>
                  <span className="recharge-summary-val recharge-summary-val--bonus">
                    +{$.formatPoints($.rechargeBonusPoints, $.localeCode)}
                  </span>
                </div>
                <div className="recharge-summary-row recharge-summary-row--total">
                  <span className="recharge-summary-label">{$.t('payment.creditedPoints')}</span>
                  <span className="recharge-summary-val recharge-summary-val--total">
                    {$.formatPoints($.rechargeCreditedPoints, $.localeCode)}
                  </span>
                </div>
              </div>
              {$.errorMessage && <p className="recharge-error-text">{$.errorMessage}</p>}
              {$.errorHintMessage && <p className="recharge-hint-text">{$.errorHintMessage}</p>}
            </div>
          </BaseDialog>
          {$.previewImage && (
            <BaseDialog show title={$.t('payment.rechargeHelp')} width="wide" closeOnClickOutside
              onClose={() => { $.previewImage = '' }}>
              <img src={$.previewImage} alt={$.t('payment.rechargeHelp')} className="mx-auto max-h-[70dvh] max-w-full object-contain" />
            </BaseDialog>
          )}
        </ui.Dynamic>
      ),
      { handle: exposedHandle },
    )
  },
)
