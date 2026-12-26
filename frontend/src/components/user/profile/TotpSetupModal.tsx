import { LiquidButton } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { TotpCodeFields, TotpVerificationField } from '@/components/auth/TotpFields'
import { ref, onMounted, onUnmounted, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { totpErrorKey } from '@/utils/totpError'
import { useAppStore } from '@/stores/app'
import { totpAPI } from '@/api'
import type { TotpSetupResponse } from '@/types'
import QRCode from 'qrcode'

import * as ui from '@/ui/view'

export default ui.view('TotpSetupModal', [], ['onClose', 'onSuccess'], [], (ctx) => {
  const emit = ctx.events<{
    close: []
    success: []
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  // Step: 0 = verify identity, 1 = QR code, 2 = verify TOTP code
  const step = ref(0)
  const methodLoading = ref(true)
  const verificationMethod = ref<'email' | 'password'>('password')
  const verifyForm = ref({ emailCode: '', password: '' })
  const sendingCode = ref(false)
  let disposed = false
  const codeCooldown = ref(0)
  const cooldownTimer = ref<ReturnType<typeof setInterval> | null>(null)

  const setupLoading = ref(false)
  const setupData = ref<TotpSetupResponse | null>(null)
  const verifying = ref(false)
  const code = ref<string[]>([])
  const qrCodeDataUrl = ref('')

  const stepDescription = computed(() => {
    switch (step.value) {
      case 0:
        return verificationMethod.value === 'email'
          ? t('profile.totp.verifyEmailFirst')
          : t('profile.totp.verifyPasswordFirst')
      case 1:
        return t('profile.totp.setupStep1')
      case 2:
        return t('profile.totp.setupStep2')
      default:
        return ''
    }
  })

  const canProceedFromVerify = computed(() => {
    if (verificationMethod.value === 'email') {
      return verifyForm.value.emailCode.length === 6
    }
    return verifyForm.value.password.length > 0
  })

  // Generate QR code as base64 when setupData changes
  watch(
    () => setupData.value?.qr_code_url,
    async (url) => {
      if (url) {
        try {
          qrCodeDataUrl.value = await QRCode.toDataURL(url, {
            width: 200,
            margin: 2,
            color: {
              dark: '#000000',
              light: '#ffffff',
            },
          })
        } catch (err) {
          console.error('Failed to generate QR code:', err)
        }
      }
    },
    { immediate: true },
  )

  const copySecret = async () => {
    if (setupData.value) {
      try {
        await navigator.clipboard.writeText(setupData.value.secret)
        appStore.showSuccess(t('common.copied'))
      } catch {
        appStore.showError(t('common.copyFailed'))
      }
    }
  }

  const loadVerificationMethod = async () => {
    methodLoading.value = true
    try {
      const method = await totpAPI.getVerificationMethod()
      verificationMethod.value = method.method
    } catch (err) {
      appStore.showError(t(totpErrorKey(err, 'common.error')))
      emit('close')
    } finally {
      methodLoading.value = false
    }
  }

  const handleSendCode = async () => {
    sendingCode.value = true
    try {
      await totpAPI.sendVerifyCode()
      if (disposed) return
      appStore.showSuccess(t('profile.totp.codeSent'))
      // Start cooldown
      codeCooldown.value = 60
      if (cooldownTimer.value) {
        clearInterval(cooldownTimer.value)
        cooldownTimer.value = null
      }
      cooldownTimer.value = setInterval(() => {
        codeCooldown.value--
        if (codeCooldown.value <= 0) {
          if (cooldownTimer.value) {
            clearInterval(cooldownTimer.value)
            cooldownTimer.value = null
          }
        }
      }, 1000)
    } catch (err) {
      appStore.showError(t(totpErrorKey(err, 'profile.totp.sendCodeFailed')))
    } finally {
      sendingCode.value = false
    }
  }

  const handleVerifyAndSetup = async () => {
    setupLoading.value = true

    try {
      const request =
        verificationMethod.value === 'email'
          ? { email_code: verifyForm.value.emailCode }
          : { password: verifyForm.value.password }

      setupData.value = await totpAPI.initiateSetup(request)
      step.value = 1
    } catch (err) {
      appStore.showError(t(totpErrorKey(err, 'profile.totp.setupFailed')))
    } finally {
      setupLoading.value = false
    }
  }

  const handleVerify = async () => {
    const totpCode = code.value.join('')
    if (totpCode.length !== 6 || !setupData.value) return

    verifying.value = true

    try {
      await totpAPI.enable({
        totp_code: totpCode,
        setup_token: setupData.value.setup_token,
      })
      appStore.showSuccess(t('profile.totp.enableSuccess'))
      emit('success')
    } catch (err) {
      appStore.showError(t(totpErrorKey(err, 'auth.totp.verifyFailed')))
      code.value = []
    } finally {
      verifying.value = false
    }
  }

  onMounted(() => {
    loadVerificationMethod()
  })

  onUnmounted(() => {
    disposed = true
    if (cooldownTimer.value) {
      clearInterval(cooldownTimer.value)
      cooldownTimer.value = null
    }
  })

  return () => (
    <BaseDialog show width="narrow" title={t('profile.totp.setupTitle')} showCloseButton={false}
      closeOnClickOutside onClose={() => emit('close')} slots={{ footer: () => (
        <div className="flex flex-wrap justify-end gap-2">
          {step.value === 2 ? (
            <>
              <LiquidButton variant="outline" type="button" onClick={() => { step.value = 1 }}>
                {t('common.back')}
              </LiquidButton>
              <LiquidButton type="submit" form="totp-verify" disabled={verifying.value || code.value.join('').length !== 6}>
                {t(verifying.value ? 'common.verifying' : 'profile.totp.verify')}
              </LiquidButton>
            </>
          ) : (
            <>
              <LiquidButton variant="outline" type="button" onClick={() => emit('close')}>{t('common.cancel')}</LiquidButton>
              {step.value === 0 ? (
                <LiquidButton type="button" disabled={methodLoading.value || !canProceedFromVerify.value || setupLoading.value}
                  loading={setupLoading.value} loadingText={t('common.loading')} onClick={handleVerifyAndSetup}>
                  {t('common.next')}
                </LiquidButton>
              ) : (
                <LiquidButton type="button" disabled={!setupData.value} onClick={() => { step.value = 2 }}>
                  {t('common.next')}
                </LiquidButton>
              )}
            </>
          )}
        </div>
      ) }}>
      <div className="grid min-w-0 gap-4">
        <p className="text-sm text-muted-foreground">{stepDescription.value}</p>
        {step.value === 0 && (methodLoading.value ? <LoadingSpinner /> : (
          <TotpVerificationField method={verificationMethod.value} form={verifyForm.value}
            sending={sendingCode.value} cooldown={codeCooldown.value} onSend={handleSendCode} />
        ))}
        {step.value === 1 && setupData.value && (
          <>
            {qrCodeDataUrl.value && (
              <img src={qrCodeDataUrl.value} alt={t('common.qrCode')} className="mx-auto w-48 max-w-full rounded-lg" />
            )}
            <div className="grid gap-1">
              <p className="text-sm">{t('profile.totp.manualEntry')}</p>
              <div className="flex min-w-0 items-center justify-between gap-2 rounded-lg bg-muted p-2">
                <code className="min-w-0 break-all text-sm">{setupData.value.secret}</code>
                <LiquidButton type="button" variant="outline" size="sm" onClick={copySecret}>{t('common.copy')}</LiquidButton>
              </div>
            </div>
          </>
        )}
        {step.value === 2 && (
          <form id="totp-verify" className="grid gap-2" onSubmit={event => {
            event.preventDefault()
            if (!verifying.value && code.value.join('').length === 6) void handleVerify()
          }}>
            <span className="text-center text-sm font-medium">{t('auth.totp.enterCode')}</span>
            <TotpCodeFields disabled={verifying.value} digits={code.value} onChange={next => { code.value = next }} />
          </form>
        )}
      </div>
    </BaseDialog>
  )
})
