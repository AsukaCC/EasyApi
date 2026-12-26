import PasswordStrength from '@/components/auth/PasswordStrength'
import { passwordIssue } from '@/utils/passwordPolicy'
import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import { AuthLayout } from '@/components/layout'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, ref, watch } from '@/ui/state'
import TotpLoginModal from '@/components/auth/TotpLoginModal'
import { useI18n } from '@/i18n'
import { useRoute, useRouter } from '@/router/navigation'
import { useClipboard } from '@/composables/useClipboard'
import { useAppStore, useAuthStore } from '@/stores'
import { apiClient } from '@/api/client'
import { buildApiUrl } from '@/api/url'
import { exchangePendingOAuthCompletion, persistOAuthTokenContext, type OAuthTokenResponse } from '@/api/auth'
import {
  clearAllAffiliateReferralCodes,
  loadOAuthAffiliateCode,
  oauthAffiliatePayload,
} from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view('OAuthCallbackView', [], [], [], (ctx) => {
  const route = useRoute()
  const router = useRouter()
  const { t } = useI18n()
  const { copyToClipboard } = useClipboard()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const isProcessing = ref(true)
  const isSubmitting = ref(false)
  const needsRegistrationCompletion = ref(false)
  const invitationRequired = ref(false)
  const registrationEmail = ref('')
  const password = ref('')
  const confirmPassword = ref('')
  const invitationCode = ref('')
  const registrationError = ref('')
  const pendingProvider = ref<'github' | 'google'>('github')
  const redirectTo = ref('/dashboard')
  const invalidCallback = ref(false)
  const factorToken = ref('')
  const factorEmail = ref('')
  const factorModal = handleRef<React.ComponentRef<typeof TotpLoginModal> | null>(null)
  const EMAIL_OAUTH_PENDING_PROVIDER_KEY = 'email_oauth_pending_provider'

  type EmailOAuthPendingCompletion = Partial<OAuthTokenResponse> & {
    error?: string
    provider?: string
    redirect?: string
    email?: string
    resolved_email?: string
    invitation_required?: boolean
  }

  const code = computed(() => (route.query.code as string) || '')
  const state = computed(() => (route.query.state as string) || '')
  const error = computed(
    () => (route.query.error as string) || (route.query.error_description as string) || '',
  )

  const fullUrl = computed(() => {
    if (typeof window === 'undefined') return ''
    return window.location.origin + window.location.pathname + window.location.search
  })
  const providerName = computed(() => (pendingProvider.value === 'google' ? 'Google' : 'GitHub'))
  const registrationHint = computed(() =>
    invitationRequired.value
      ? t('auth.oauthRegistration.invitationRequired', { providerName: providerName.value })
      : '',
  )
  const canSubmitRegistration = computed(() => {
    if (!registrationEmail.value.trim()) return false
    if (passwordIssue(password.value)) return false
    if (password.value !== confirmPassword.value) return false
    if (invitationRequired.value && !invitationCode.value.trim()) return false
    return true
  })

  function parseFragmentParams(): URLSearchParams {
    const raw = typeof window !== 'undefined' ? window.location.hash : ''
    const hash = raw.startsWith('#') ? raw.slice(1) : raw
    return new URLSearchParams(hash)
  }

  function readTokenResponse(params: URLSearchParams): OAuthTokenResponse | null {
    const accessToken = params.get('access_token')?.trim() || ''
    if (!accessToken) return null

    const response: OAuthTokenResponse = { access_token: accessToken }
    const refreshToken = params.get('refresh_token')?.trim() || ''
    if (refreshToken) response.refresh_token = refreshToken
    const expiresIn = Number.parseInt(params.get('expires_in')?.trim() || '', 10)
    if (Number.isFinite(expiresIn) && expiresIn > 0) response.expires_in = expiresIn
    const tokenType = params.get('token_type')?.trim() || ''
    if (tokenType) response.token_type = tokenType
    return response
  }

  function sanitizeRedirectPath(path: string | null | undefined): string {
    if (!path) return '/dashboard'
    if (!path.startsWith('/')) return '/dashboard'
    if (path.startsWith('//')) return '/dashboard'
    if (path.includes('\\')) return '/dashboard'
    if (path.includes('://')) return '/dashboard'
    if (path.includes('\n') || path.includes('\r')) return '/dashboard'
    return path
  }

  function readPendingEmailOAuthProvider(): 'github' | 'google' | null {
    if (typeof window === 'undefined') return null
    const provider = window.sessionStorage.getItem(EMAIL_OAUTH_PENDING_PROVIDER_KEY)
    if (provider === 'github' || provider === 'google') return provider
    return null
  }

  function redirectProviderCallbackToBackend(provider: 'github' | 'google'): void {
    if (typeof window === 'undefined') return
    const params = new URLSearchParams()
    for (const [key, value] of Object.entries(route.query)) {
      if (Array.isArray(value)) {
        value.forEach((item) => {
          if (item != null) params.append(key, String(item))
        })
      } else if (value != null) {
        params.set(key, String(value))
      }
    }
    const suffix = params.toString() ? `?${params.toString()}` : ''
    window.location.href = buildApiUrl(`/auth/oauth/${provider}/callback${suffix}`)
  }

  async function finalizeTokenResponse(tokenResponse: OAuthTokenResponse, redirect: string) {
    persistOAuthTokenContext(tokenResponse)
    await authStore.setToken(tokenResponse.access_token)
    if (typeof window !== 'undefined') {
      window.sessionStorage.removeItem(EMAIL_OAUTH_PENDING_PROVIDER_KEY)
    }
    clearAllAffiliateReferralCodes()
    appStore.showSuccess(t('auth.loginSuccess'))
    await router.replace(sanitizeRedirectPath(redirect))
  }

  function hasOAuthTokenResponse(value: Partial<OAuthTokenResponse>): value is OAuthTokenResponse {
    return typeof value.access_token === 'string' && value.access_token.trim() !== ''
  }

  async function resumePendingEmailOAuth() {
    isProcessing.value = true
    try {
      const completion = (await exchangePendingOAuthCompletion()) as EmailOAuthPendingCompletion
      const completionRedirect = completion.redirect || '/dashboard'
      if (hasOAuthTokenResponse(completion)) {
        await finalizeTokenResponse(completion, completionRedirect)
        return
      }

      const provider = String(completion.provider || '').toLowerCase()
      if (provider === 'github' || provider === 'google') {
        pendingProvider.value = provider
      }
      redirectTo.value = sanitizeRedirectPath(completionRedirect)

      if (
        completion.error === 'invitation_required' ||
        completion.error === 'registration_completion_required'
      ) {
        invitationRequired.value =
          completion.error === 'invitation_required' || completion.invitation_required === true
        registrationEmail.value = String(completion.resolved_email || completion.email || '').trim()
        needsRegistrationCompletion.value = true
        isProcessing.value = false
        return
      }

      invalidCallback.value = true
    } catch (e: unknown) {
      const err = e as { message?: string; response?: { data?: { message?: string } } }
      const message = err.response?.data?.message || err.message || t('auth.loginFailed')
      appStore.showError(message)
      invalidCallback.value = true
    } finally {
      if (!needsRegistrationCompletion.value) {
        isProcessing.value = false
      }
    }
  }

  async function handleSubmitRegistration() {
    registrationError.value = ''
    if (!registrationEmail.value.trim()) {
      registrationError.value = t('auth.emailRequired')
      return
    }
    const issue = passwordIssue(password.value)
    if (issue) {
      registrationError.value = t(issue)
      return
    }
    if (password.value !== confirmPassword.value) {
      registrationError.value = t('auth.passwordsDoNotMatch')
      return
    }
    const code = invitationCode.value.trim()
    if (invitationRequired.value && !code) return

    isSubmitting.value = true
    try {
      const payload: { password: string; invitation_code?: string; aff_code?: string } = {
        password: password.value,
        ...oauthAffiliatePayload(loadOAuthAffiliateCode()),
      }
      if (invitationRequired.value) {
        payload.invitation_code = code
      }
      const { data } = await apiClient.post<OAuthTokenResponse>(
        `/auth/oauth/${pendingProvider.value}/complete-registration`,
        payload,
      )
      await finalizeTokenResponse(data, redirectTo.value)
    } catch (e: unknown) {
      const err = e as { message?: string; response?: { data?: { message?: string } } }
      registrationError.value =
        err.response?.data?.message || err.message || t('auth.oauthRegistration.completeRegistrationFailed')
    } finally {
      isSubmitting.value = false
    }
  }

  async function cancelFactor() {
    factorToken.value = ''
    window.sessionStorage.removeItem(EMAIL_OAUTH_PENDING_PROVIDER_KEY)
    await router.replace('/login')
  }

  async function verifyFactor(code: string) {
    factorModal.value?.setVerifying(true)
    try {
      await authStore.login2FA(factorToken.value, code)
    } catch (error: unknown) {
      factorModal.value?.setError(error)
      return
    }
    isProcessing.value = true
    factorToken.value = ''
    window.sessionStorage.removeItem(EMAIL_OAUTH_PENDING_PROVIDER_KEY)
    clearAllAffiliateReferralCodes()
    appStore.showSuccess(t('auth.loginSuccess'))
    await router.replace(redirectTo.value)
  }

  onMounted(async () => {
    const params = parseFragmentParams()
    const tokenResponse = readTokenResponse(params)
    const fragmentError = params.get('error') || ''
    const fragmentErrorDescription = params.get('error_description') || params.get('error_message') || ''

    if (params.get('requires_2fa') === 'true') {
      window.history.replaceState(window.history.state, '', window.location.pathname + window.location.search)
      factorToken.value = params.get('temp_token')?.trim() || ''
      factorEmail.value = params.get('user_email_masked') || ''
      redirectTo.value = sanitizeRedirectPath(params.get('redirect'))
      isProcessing.value = false
      invalidCallback.value = !factorToken.value
      return
    }

    if (fragmentError) {
      window.history.replaceState(window.history.state, '', window.location.pathname)
      appStore.showError(fragmentError === 'GOOGLE_LINK_REQUIRED' || fragmentErrorDescription === 'GOOGLE_LINK_REQUIRED'
        ? t('auth.googleLinkRequired') : t('auth.loginFailed'))
      await router.replace('/login')
      return
    }
    if (!tokenResponse) {
      if (route.path === '/auth/oauth/callback') {
        const pendingEmailOAuthProvider = readPendingEmailOAuthProvider()
        if (pendingEmailOAuthProvider && code.value && state.value) {
          redirectProviderCallbackToBackend(pendingEmailOAuthProvider)
          return
        }
        await resumePendingEmailOAuth()
      } else {
        isProcessing.value = false
      }
      return
    }

    window.history.replaceState(window.history.state, '', window.location.pathname)
    isProcessing.value = true
    try {
      await finalizeTokenResponse(tokenResponse, params.get('redirect') || '/dashboard')
    } catch (error: unknown) {
      const message = (error as { message?: string })?.message || t('auth.loginFailed')
      appStore.showError(message)
      invalidCallback.value = true
      isProcessing.value = false
    }
  })

  watch(
    error,
    (message) => {
      if (message) {
        appStore.showError(message)
      }
    },
    { immediate: true },
  )

  const copy = (value: string) => {
    if (!value) return
    copyToClipboard(value)
  }

  const $ = ui.bindings({
    factorToken,
    factorEmail,
    verifyFactor,
    cancelFactor,
    t,
    isProcessing,
    providerName,
    registrationHint,
    registrationEmail,
    isSubmitting,
    handleSubmitRegistration,
    password,
    confirmPassword,
    invitationCode,
    invitationRequired,
    registrationError,
    canSubmitRegistration,
    needsRegistrationCompletion,
    router,
    invalidCallback,
    code,
    copy,
    state,
    fullUrl,
  })
  return () => {
    if ($.factorToken) {
      return (
        <TotpLoginModal
          {...ui.props({
            ref: ctx.attach('factorModal', factorModal),
            tempToken: $.factorToken,
            userEmailMasked: $.factorEmail,
            onVerify: $.verifyFactor,
            onCancel: $.cancelFactor,
          })}
        />
      )
    }
    if ($.isProcessing) return <LoadingState variant="page" />
    if ($.needsRegistrationCompletion) {
      return (
        <AuthLayout>
          <h1 className="text-center text-xl font-semibold">
            {$.t('auth.oauthRegistration.callbackTitle', { providerName: $.providerName })}
          </h1>
          <form className="grid min-w-0 gap-4" onSubmit={event => {
            event.preventDefault()
            if (!$.isSubmitting && $.canSubmitRegistration) void $.handleSubmitRegistration()
          }}>
            <div className="grid gap-1.5">
              <LiquidLabel htmlFor="registration-email">{$.t('auth.emailLabel')}</LiquidLabel>
              <LiquidInput type="email" id="registration-email" value={$.registrationEmail} readOnly autoComplete="username" />
            </div>
            <div className="grid gap-1.5">
              <LiquidLabel htmlFor="registration-password">{$.t('auth.passwordLabel')}</LiquidLabel>
              <LiquidInput id="registration-password" type="password" autoComplete="new-password" required
                aria-describedby="registration-password-hint"
                aria-invalid={Boolean($.password && passwordIssue($.password))}
                placeholder={$.t('auth.createPasswordPlaceholder')} value={$.password} disabled={$.isSubmitting}
                onChange={event => { $.password = event.currentTarget.value }} />
              <PasswordStrength id="registration-password-hint" value={$.password} />
            </div>
            <div className="grid gap-1.5">
              <LiquidLabel htmlFor="registration-confirm">{$.t('auth.confirmPassword')}</LiquidLabel>
              <LiquidInput id="registration-confirm" type="password" autoComplete="new-password" required
                placeholder={$.t('auth.confirmPasswordPlaceholder')} value={$.confirmPassword} disabled={$.isSubmitting}
                aria-invalid={!!$.confirmPassword && $.password !== $.confirmPassword}
                onChange={event => { $.confirmPassword = event.currentTarget.value }} />
              {$.confirmPassword && $.password !== $.confirmPassword && (
                <p className="text-xs text-destructive" role="status">{$.t('auth.passwordsDoNotMatch')}</p>
              )}
            </div>
            {$.invitationRequired && (
              <div className="grid gap-1.5">
                <LiquidLabel htmlFor="registration-invitation">{$.registrationHint}</LiquidLabel>
                <LiquidInput id="registration-invitation" required autoComplete="off" disabled={$.isSubmitting}
                  placeholder={$.t('auth.invitationCodePlaceholder')} value={$.invitationCode}
                  onChange={event => { $.invitationCode = event.currentTarget.value }} />
              </div>
            )}
            {$.registrationError && <p role="alert" className="text-sm text-destructive">{$.registrationError}</p>}
            <LiquidButton type="submit" loading={$.isSubmitting} disabled={!$.canSubmitRegistration || $.isSubmitting}>
              {$.t('auth.oauthRegistration.completeRegistration')}
            </LiquidButton>
          </form>
        </AuthLayout>
      )
    }
    if ($.invalidCallback) {
      return (
        <AuthLayout>
          <h1 className="text-center text-xl font-semibold">{$.t('auth.oauth.invalidCallbackTitle')}</h1>
          <p role="alert" className="text-sm text-muted-foreground">{$.t('auth.oauth.invalidCallbackHint')}</p>
          <LiquidButton type="button" onClick={() => { void $.router.replace('/login') }}>
            {$.t('auth.backToLogin')}
          </LiquidButton>
        </AuthLayout>
      )
    }
    // Manual upstream authorization has a separate copy-back workflow.
    return (
      <AuthLayout>
        <h1 className="text-center text-xl font-semibold">{$.t('auth.oauth.callbackTitle')}</h1>
        <p className="text-sm text-muted-foreground">{$.t('auth.oauth.callbackHint')}</p>
        {(['code', 'state', 'fullUrl'] as const).map(field => (
          <div key={field} className="grid min-w-0 gap-1.5">
            <LiquidLabel htmlFor={field}>{$.t('auth.oauth.' + field)}</LiquidLabel>
            <div className="flex min-w-0 items-center gap-2">
              <LiquidInput id={field} value={$[field]} autoComplete="off" readOnly />
              <LiquidButton type="button" variant="outline" disabled={!$[field]} onClick={() => $.copy($[field])}>
                {$.t('common.copy')}
              </LiquidButton>
            </div>
          </div>
        ))}
      </AuthLayout>
    )
  }
})
