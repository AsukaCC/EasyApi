import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidInput } from '@/components/liquid'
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
  const isProcessing = ref(false)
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
    return window.location.href
  })
  const providerName = computed(() => (pendingProvider.value === 'google' ? 'Google' : 'GitHub'))
  const registrationHint = computed(() =>
    invitationRequired.value
      ? t('auth.oidc.invitationRequired', { providerName: providerName.value })
      : t('auth.oidc.completeRegistration'),
  )
  const canSubmitRegistration = computed(() => {
    if (!registrationEmail.value.trim()) return false
    if (password.value.length < 6) return false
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

      appStore.showError(completion.error || t('auth.loginFailed'))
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
    if (password.value.length < 6) {
      registrationError.value = t('auth.passwordMinLength')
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
        err.response?.data?.message || err.message || t('auth.oidc.completeRegistrationFailed')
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
      const err = error as { message?: string; response?: { data?: { message?: string } } }
      factorModal.value?.setError(err.response?.data?.message || err.message || t('profile.totp.loginFailed'))
      factorModal.value?.setVerifying(false)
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
      invalidCallback.value = !factorToken.value
      return
    }

    if (fragmentError) {
      appStore.showError(fragmentErrorDescription || fragmentError)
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
      }
      return
    }

    isProcessing.value = true
    try {
      await finalizeTokenResponse(tokenResponse, params.get('redirect') || '/dashboard')
    } catch (error: unknown) {
      const message = (error as { message?: string })?.message || t('auth.loginFailed')
      appStore.showError(message)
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
  return () => (
    <div className="views-auth-oauth-callback-view__panel">
      {
        <div className="views-auth-oauth-callback-view__panel-2">
          {$.factorToken ? (
            <TotpLoginModal
              {...ui.props({
                ref: ctx.attach('factorModal', factorModal),
                tempToken: $.factorToken,
                userEmailMasked: $.factorEmail,
                onVerify: $.verifyFactor,
                onCancel: $.cancelFactor,
              })}
            />
          ) : $.isProcessing ? (
            <div className="views-auth-oauth-callback-view__panel-3 card-body card">
              {<div className="views-auth-oauth-callback-view__panel-4" />}
              {
                <h1 className="views-auth-oauth-callback-view__heading">
                  {ui.text($.t('auth.oauth.callbackTitle'))}
                </h1>
              }
              {
                <p className="views-auth-oauth-callback-view__description">
                  {ui.text($.t('auth.oauth.callbackHint'))}
                </p>
              }
            </div>
          ) : $.needsRegistrationCompletion ? (
            <div className="views-auth-oauth-callback-view__panel-5 card-body card">
              {
                <h1 className="views-auth-oauth-callback-view__heading-2">
                  {ui.text(
                    $.t('auth.oidc.callbackTitle', {
                      providerName: $.providerName,
                    }),
                  )}
                </h1>
              }
              {<p className="views-auth-oauth-callback-view__description">{ui.text($.registrationHint)}</p>}
              {
                <div className="views-auth-oauth-callback-view__panel-6">
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.emailLabel'))}</label>}
                      {
                        <LiquidInput
                          {...ui.dom({
                            className: 'views-auth-oauth-callback-view__field input',
                            type: 'email',
                            value: $.registrationEmail,
                            readOnly: true,
                            disabled: true,
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.passwordLabel'))}</label>}
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              type: 'password',
                              className: 'views-auth-oauth-callback-view__field input',
                              placeholder: $.t('auth.createPasswordPlaceholder'),
                              disabled: $.isSubmitting,
                              autoComplete: 'new-password',
                              onKeyUp: ui.event(['enter'], $.handleSubmitRegistration),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.password,
                              ($next: any) => {
                                $.password = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.confirmPassword'))}</label>}
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              type: 'password',
                              className: 'views-auth-oauth-callback-view__field input',
                              placeholder: $.t('auth.confirmPasswordPlaceholder'),
                              disabled: $.isSubmitting,
                              autoComplete: 'new-password',
                              onKeyUp: ui.event(['enter'], $.handleSubmitRegistration),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.confirmPassword,
                              ($next: any) => {
                                $.confirmPassword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {$.invitationRequired ? (
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.invitationCodeLabel'))}</label>}
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'views-auth-oauth-callback-view__field input',
                              placeholder: $.t('auth.invitationCodePlaceholder'),
                              disabled: $.isSubmitting,
                              onKeyUp: ui.event(['enter'], $.handleSubmitRegistration),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.invitationCode,
                              ($next: any) => {
                                $.invitationCode = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  ) : null}
                  {$.registrationError ? (
                    <p className="views-auth-oauth-callback-view__description-2">
                      {ui.text($.registrationError)}
                    </p>
                  ) : null}
                  {
                    <LiquidButton
                      {...ui.props({
                        className: 'views-auth-oauth-callback-view__field',
                        type: 'button',
                        disabled: $.isSubmitting || !$.canSubmitRegistration,
                        onClick: $.handleSubmitRegistration,
                      })}
                    >
                      {ui.text(
                        $.isSubmitting ? $.t('common.processing') : $.t('auth.oidc.completeRegistration'),
                      )}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          ) : $.invalidCallback ? (
            <div className="views-auth-oauth-callback-view__panel-3 card-body card">
              {
                <h1 className="views-auth-oauth-callback-view__heading-2">
                  {ui.text($.t('auth.oauth.invalidCallbackTitle'))}
                </h1>
              }
              {
                <p className="views-auth-oauth-callback-view__description">
                  {ui.text($.t('auth.oauth.invalidCallbackHint'))}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    className: 'views-auth-oauth-callback-view__action',
                    type: 'button',
                    onClick: () => {
                      $.router.replace('/login')
                    },
                  })}
                >
                  {ui.text($.t('auth.backToLogin'))}
                </LiquidButton>
              }
            </div>
          ) : (
            <div className="views-auth-oauth-callback-view__panel-5 card-body card">
              {
                <h1 className="views-auth-oauth-callback-view__heading-2">
                  {ui.text($.t('auth.oauth.callbackTitle'))}
                </h1>
              }
              {
                <p className="views-auth-oauth-callback-view__description">
                  {ui.text($.t('auth.oauth.callbackHint'))}
                </p>
              }
              {
                <div className="views-auth-oauth-callback-view__panel-6">
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.oauth.code'))}</label>}
                      {
                        <div className="views-auth-oauth-callback-view__panel-7">
                          {
                            <LiquidInput
                              {...ui.dom({
                                className: 'views-auth-oauth-callback-view__field-2 input',
                                value: $.code,
                                readOnly: true,
                              })}
                            />
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                className: '',
                                type: 'button',
                                disabled: !$.code,
                                onClick: () => {
                                  $.copy($.code)
                                },
                              })}
                            >
                              {ui.text($.t('common.copy'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.oauth.state'))}</label>}
                      {
                        <div className="views-auth-oauth-callback-view__panel-7">
                          {
                            <LiquidInput
                              {...ui.dom({
                                className: 'views-auth-oauth-callback-view__field-2 input',
                                value: $.state,
                                readOnly: true,
                              })}
                            />
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                className: '',
                                type: 'button',
                                disabled: !$.state,
                                onClick: () => {
                                  $.copy($.state)
                                },
                              })}
                            >
                              {ui.text($.t('common.copy'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('auth.oauth.fullUrl'))}</label>}
                      {
                        <div className="views-auth-oauth-callback-view__panel-7">
                          {
                            <LiquidInput
                              {...ui.dom({
                                className: 'views-auth-oauth-callback-view__field-3 input',
                                value: $.fullUrl,
                                readOnly: true,
                              })}
                            />
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                variant: 'outline',
                                className: '',
                                type: 'button',
                                disabled: !$.fullUrl,
                                onClick: () => {
                                  $.copy($.fullUrl)
                                },
                              })}
                            >
                              {ui.text($.t('common.copy'))}
                            </LiquidButton>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          )}
        </div>
      }
    </div>
  )
})
