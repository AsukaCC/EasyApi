import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import type { OAuthLoginStart } from '@/api/auth'
import { resolveAffiliateReferralCode, storeOAuthAffiliateCode } from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view(
  'OidcOAuthSection',
  ['disabled', 'affCode', 'promoCode', 'providerName', 'showDivider'],
  ['onStart'],
  ['disabled'],
  (ctx) => {
    const props = ctx.defaults<{
      disabled?: boolean
      affCode?: string
      promoCode?: string
      providerName?: string
      showDivider?: boolean
    }>({
      providerName: 'OIDC',
      showDivider: true,
    })
    const emit = ctx.events<{
      start: [request: OAuthLoginStart]
    }>()

    const route = useRoute()
    const { t } = useI18n()

    const normalizedProviderName = computed(() => {
      const name = props.providerName?.trim()
      return name || 'OIDC'
    })

    const providerInitial = computed(() => normalizedProviderName.value.charAt(0).toUpperCase() || 'O')

    function startLogin(): void {
      const redirectTo = (route.query.redirect as string) || '/dashboard'
      storeOAuthAffiliateCode(
        resolveAffiliateReferralCode(props.affCode, route.query.aff, route.query.aff_code),
      )
      const params: Record<string, string> = { redirect: redirectTo }
      const promoCode = props.promoCode?.trim()
      if (promoCode) {
        params.promo_code = promoCode
      }
      emit('start', { provider: 'oidc', params })
    }

    const $ = ui.bindings({ startLogin, providerInitial, t, normalizedProviderName })
    return () => (
      <div className="components-auth-oidc-oauth-section__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'outline',
              type: 'button',
              disabled: ctx.props.disabled,
              className: 'components-auth-oidc-oauth-section__action btn btn-secondary',
              onClick: $.startLogin,
            })}
          >
            {<span className="components-auth-oidc-oauth-section__text">{ui.text($.providerInitial)}</span>}{' '}
            {ui.text(
              $.t('auth.oidc.signIn', {
                providerName: $.normalizedProviderName,
              }),
            )}
          </LiquidButton>
        }
        {ctx.props.showDivider ? (
          <div className="components-auth-oidc-oauth-section__panel-2">
            {<div className="components-auth-oidc-oauth-section__panel-3" />}
            {
              <span className="components-auth-oidc-oauth-section__text-2">
                {ui.text($.t('auth.oauthOrContinue'))}
              </span>
            }
            {<div className="components-auth-oidc-oauth-section__panel-3" />}
          </div>
        ) : null}
      </div>
    )
  },
)
