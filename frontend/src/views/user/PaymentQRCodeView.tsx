import { LiquidButton, buttonVariants } from '@/components/liquid'
import { ref, computed, onMounted, onUnmounted, watch, nextTick } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import { usePaymentStore } from '@/stores/payment'
import { paymentAPI } from '@/api/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import { useAppStore } from '@/stores'
import { isBuiltInAlipayMethod, isBuiltInWxpayMethod } from '@/components/payment/providerConfig'
import QRCode from 'qrcode'
import alipayIcon from '@/assets/icons/alipay.svg'
import wxpayIcon from '@/assets/icons/wxpay.svg'

import * as ui from '@/ui/view'

export default ui.view('PaymentQRCodeView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const route = useRoute()
  const router = useRouter()
  const paymentStore = usePaymentStore()
  const appStore = useAppStore()

  const qrCanvas = ref<HTMLCanvasElement | null>(null)
  const qrUrl = ref('')
  const payUrl = ref('')
  const orderId = ref('')
  const remainingSeconds = ref(0)
  const expired = ref(false)
  const cancelling = ref(false)
  const paymentType = ref('')

  let pollTimer: ReturnType<typeof setInterval> | null = null
  let countdownTimer: ReturnType<typeof setInterval> | null = null

  const countdownDisplay = computed(() => {
    const m = Math.floor(remainingSeconds.value / 60)
    const s = remainingSeconds.value % 60
    return m.toString().padStart(2, '0') + ':' + s.toString().padStart(2, '0')
  })

  const isAlipay = computed(() => isBuiltInAlipayMethod(paymentType.value))
  const isWxpay = computed(() => isBuiltInWxpayMethod(paymentType.value))

  const scanTitle = computed(() => {
    if (isAlipay.value) return t('payment.qr.scanAlipay')
    if (isWxpay.value) return t('payment.qr.scanWxpay')
    return t('payment.qr.scanToPay')
  })

  const scanHint = computed(() => {
    if (isAlipay.value) return t('payment.qr.scanAlipayHint')
    if (isWxpay.value) return t('payment.qr.scanWxpayHint')
    return ''
  })

  function getLogoForType(): string | null {
    if (isAlipay.value) return alipayIcon
    if (isWxpay.value) return wxpayIcon
    return null
  }

  async function renderQR() {
    await nextTick()
    if (!qrCanvas.value || !qrUrl.value) return

    // Use medium error correction to support logo overlay while keeping QR code scannable
    const logoSrc = getLogoForType()
    await QRCode.toCanvas(qrCanvas.value, qrUrl.value, {
      width: 256,
      margin: 2,
      errorCorrectionLevel: logoSrc ? 'M' : 'L',
    })

    if (!logoSrc) return

    // Draw logo in center of QR code
    const canvas = qrCanvas.value
    const ctx = canvas.getContext('2d')
    if (!ctx) return

    const img = new Image()
    img.src = logoSrc
    img.onload = () => {
      const logoSize = 48
      const x = (canvas.width - logoSize) / 2
      const y = (canvas.height - logoSize) / 2
      // White background with rounded corners
      const pad = 5
      ctx.fillStyle = '#FFFFFF'
      ctx.beginPath()
      const r = 6
      ctx.moveTo(x - pad + r, y - pad)
      ctx.arcTo(x + logoSize + pad, y - pad, x + logoSize + pad, y + logoSize + pad, r)
      ctx.arcTo(x + logoSize + pad, y + logoSize + pad, x - pad, y + logoSize + pad, r)
      ctx.arcTo(x - pad, y + logoSize + pad, x - pad, y - pad, r)
      ctx.arcTo(x - pad, y - pad, x + logoSize + pad, y - pad, r)
      ctx.fill()
      // Draw logo
      ctx.drawImage(img, x, y, logoSize, logoSize)
    }
  }

  let pollInFlight = false
  async function pollStatus() {
    if (!orderId.value) return
    // 防重入：接口响应慢于 3 秒轮询间隔时避免并发重叠请求与重复跳转。
    if (pollInFlight) return
    pollInFlight = true
    try {
      const order = await paymentStore.pollOrderStatus(orderId.value)
      if (!order) return
      // 定时器已被 cleanup 清除时不再执行终态跳转（响应可能在 cleanup 后才回来）。
      if (!pollTimer) return
      if (order.status === 'COMPLETED' || order.status === 'PAID') {
        cleanup()
        router.push({
          path: '/payment/result',
          query: { order_id: String(orderId.value), status: 'success' },
        })
      } else if (order.status === 'EXPIRED' || order.status === 'CANCELLED' || order.status === 'FAILED') {
        cleanup()
        expired.value = true
      }
    } finally {
      pollInFlight = false
    }
  }

  function startCountdown(seconds: number) {
    remainingSeconds.value = Math.max(0, seconds)
    const deadline = Date.now() + remainingSeconds.value * 1000
    if (remainingSeconds.value <= 0) {
      expired.value = true
      return
    }
    countdownTimer = setInterval(() => {
      remainingSeconds.value = Math.max(0, Math.floor((deadline - Date.now()) / 1000))
      if (remainingSeconds.value <= 0) {
        expired.value = true
        cleanup()
      }
    }, 1000)
  }

  async function handleCancel() {
    if (!orderId.value || cancelling.value) return
    cancelling.value = true
    try {
      await paymentAPI.cancelOrder(orderId.value)
      cleanup()
      router.push('/purchase')
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      cancelling.value = false
    }
  }

  function cleanup() {
    if (pollTimer) {
      clearInterval(pollTimer)
      pollTimer = null
    }
    if (countdownTimer) {
      clearInterval(countdownTimer)
      countdownTimer = null
    }
  }

  watch(qrUrl, () => renderQR())

  onMounted(() => {
    orderId.value = typeof route.query.order_id === 'string' ? route.query.order_id : ''
    qrUrl.value = String(route.query.qr || '')
    payUrl.value = String(route.query.pay_url || '')
    paymentType.value = String(route.query.payment_type || '')

    // Calculate countdown from expiresAt
    const expiresAtStr = String(route.query.expires_at || '')
    let seconds = 30 * 60 // fallback: 30 minutes
    if (expiresAtStr) {
      const expiresAt = new Date(expiresAtStr)
      const now = new Date()
      seconds = Math.floor((expiresAt.getTime() - now.getTime()) / 1000)
    }
    startCountdown(seconds)
    pollTimer = setInterval(pollStatus, 3000)
    renderQR()
  })

  onUnmounted(() => cleanup())

  const $ = ui.bindings({
    qrUrl,
    scanTitle,
    t,
    scanHint,
    expired,
    router,
    countdownDisplay,
    payUrl,
    cancelling,
    handleCancel,
    orderId,
  })
  return () => (
    <AppLayout>
      {
        <div className="views-user-payment-qrcode-view__panel">
          {
            <h2 className="views-user-payment-qrcode-view__heading">
              {ui.text($.qrUrl ? $.scanTitle : $.t('payment.qr.payInNewWindow'))}
            </h2>
          }
          {$.qrUrl ? (
            <div className="views-user-payment-qrcode-view__panel-2 card-body">
              {
                <canvas
                  {...ui.dom({
                    ref: ctx.attach('qrCanvas', qrCanvas),
                    className: 'views-user-payment-qrcode-view__canvas',
                  })}
                />
              }
            </div>
          ) : null}
          {$.qrUrl && !$.expired && $.scanHint ? (
            <p className="views-user-payment-qrcode-view__description">{ui.text($.scanHint)}</p>
          ) : null}
          {$.expired ? (
            <div className="views-user-payment-qrcode-view__panel-3">
              {
                <p className="views-user-payment-qrcode-view__description-2">
                  {ui.text($.t('payment.qr.expired'))}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    className: 'views-user-payment-qrcode-view__action',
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
            <div className="views-user-payment-qrcode-view__panel-3">
              {
                <p className="views-user-payment-qrcode-view__description-3">
                  {ui.text($.qrUrl ? $.t('payment.qr.expiresIn') : $.t('payment.qr.payInNewWindowHint'))}
                </p>
              }
              {<p className="views-user-payment-qrcode-view__description-4">{ui.text($.countdownDisplay)}</p>}
              {
                <p className="views-user-payment-qrcode-view__description-5">
                  {ui.text($.t('payment.qr.waitingPayment'))}
                </p>
              }
            </div>
          )}
          {$.payUrl && !$.qrUrl && !$.expired ? (
            <a
              {...ui.dom({
                href: $.payUrl,
                target: '_blank',
                rel: 'noopener noreferrer',
                className: buttonVariants({ variant: 'default', className: 'views-user-payment-qrcode-view__link' }),
              })}
            >
              {ui.text($.t('payment.qr.openPayWindow'))}
            </a>
          ) : null}
          {!$.expired && $.orderId ? (
            <LiquidButton
              {...ui.props({
                variant: 'outline',
                className: 'views-user-payment-qrcode-view__action-2',
                disabled: $.cancelling,
                onClick: $.handleCancel,
              })}
            >
              {ui.text($.cancelling ? $.t('common.processing') : $.t('payment.qr.cancelOrder'))}
            </LiquidButton>
          ) : null}
        </div>
      }
    </AppLayout>
  )
})
