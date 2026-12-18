import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import GitHubMark from './GitHubMark'
import GoogleMark from './GoogleMark'
import type { OAuthLoginStart } from '@/api/auth'
import { resolveAffiliateReferralCode, storeOAuthAffiliateCode } from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view(
  'EmailOAuthButtons',
  ['disabled', 'affCode', 'promoCode', 'githubEnabled', 'googleEnabled', 'showDivider'],
  ['onStart'],
  ['disabled', 'githubEnabled', 'googleEnabled'],
  (ctx) => {
    type EmailOAuthProvider = 'github' | 'google'
    const EMAIL_OAUTH_PENDING_PROVIDER_KEY = 'email_oauth_pending_provider'

    const props = ctx.defaults<{
      disabled?: boolean
      affCode?: string
      promoCode?: string
      githubEnabled?: boolean
      googleEnabled?: boolean
      showDivider?: boolean
    }>({
      showDivider: true,
    })
    const emit = ctx.events<{
      start: [request: OAuthLoginStart]
    }>()

    const route = useRoute()
    const { t } = useI18n()

    const visibleProviders = computed<EmailOAuthProvider[]>(() => {
      const providers: EmailOAuthProvider[] = []
      if (props.githubEnabled) providers.push('github')
      if (props.googleEnabled) providers.push('google')
      return providers
    })

    const hasProviders = computed(() => visibleProviders.value.length > 0)
    const hasMultipleProviders = computed(() => visibleProviders.value.length > 1)
    const providerGridClass = computed(() => [
      'email-oauth-buttons__grid',
      { 'email-oauth-buttons__grid--multiple': hasMultipleProviders.value },
    ])

    function providerLabel(provider: EmailOAuthProvider): string {
      const name = provider === 'github' ? 'GitHub' : 'Google'
      return hasMultipleProviders.value ? name : t('auth.emailOAuth.signIn', { providerName: name })
    }

    function startLogin(provider: EmailOAuthProvider): void {
      const redirectTo = (route.query.redirect as string) || '/dashboard'
      const affiliateCode = resolveAffiliateReferralCode(props.affCode, route.query.aff, route.query.aff_code)
      storeOAuthAffiliateCode(affiliateCode)
      window.sessionStorage.setItem(EMAIL_OAUTH_PENDING_PROVIDER_KEY, provider)
      const params: Record<string, string> = { redirect: redirectTo }
      if (affiliateCode) {
        params.aff_code = affiliateCode
      }
      const promoCode = props.promoCode?.trim()
      if (promoCode) {
        params.promo_code = promoCode
      }
      emit('start', { provider, params })
    }

    const $ = ui.bindings({ t, providerGridClass, visibleProviders, startLogin, providerLabel, hasProviders })
    return () =>
      $.hasProviders ? (
        <div className="components-auth-email-oauth-buttons__panel">
          {ctx.props.showDivider ? (
            <div className="components-auth-email-oauth-buttons__panel-2">
              {<div className="components-auth-email-oauth-buttons__panel-3" />}
              {
                <span className="components-auth-email-oauth-buttons__text">
                  {ui.text($.t('auth.oauthOrContinue'))}
                </span>
              }
              {<div className="components-auth-email-oauth-buttons__panel-3" />}
            </div>
          ) : null}
          {
            <div {...ui.dom({ className: $.providerGridClass })}>
              {ui.list($.visibleProviders, (provider) => (
                <LiquidButton
                  key={provider}
                  {...ui.props({
                    variant: 'outline',
                    type: 'button',
                    disabled: ctx.props.disabled,
                    className: 'components-auth-email-oauth-buttons__action btn btn-secondary',
                    onClick: () => {
                      $.startLogin(provider)
                    },
                  })}
                >
                  {provider === 'github' ? (
                    <GitHubMark
                      {...ui.props({ className: 'components-auth-email-oauth-buttons__git-hub-mark' })}
                    />
                  ) : (
                    <GoogleMark
                      {...ui.props({ className: 'components-auth-email-oauth-buttons__google-mark' })}
                    />
                  )}
                  {
                    <span className="components-auth-email-oauth-buttons__text-2">
                      {ui.text($.providerLabel(provider))}
                    </span>
                  }
                </LiquidButton>
              ))}
            </div>
          }
        </div>
      ) : null
  },
)
