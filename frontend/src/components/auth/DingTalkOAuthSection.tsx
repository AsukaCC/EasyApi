import { LiquidButton } from '@/components/liquid'
import { useRoute } from '@/router/navigation'
import { useI18n } from '@/i18n'
import type { OAuthLoginStart } from '@/api/auth'
import { resolveAffiliateReferralCode, storeOAuthAffiliateCode } from '@/utils/oauthAffiliate'

import * as ui from '@/ui/view'

export default ui.view(
  'DingTalkOAuthSection',
  ['disabled', 'affCode', 'showDivider'],
  ['onStart'],
  ['disabled'],
  (ctx) => {
    const props = ctx.defaults<{
      disabled?: boolean
      affCode?: string
      showDivider?: boolean
    }>({
      showDivider: true,
    })
    const emit = ctx.events<{
      start: [request: OAuthLoginStart]
    }>()

    const route = useRoute()
    const { t } = useI18n()

    function startLogin(): void {
      const redirectTo = (route.query.redirect as string) || '/dashboard'
      storeOAuthAffiliateCode(
        resolveAffiliateReferralCode(props.affCode, route.query.aff, route.query.aff_code),
      )
      emit('start', { provider: 'dingtalk', params: { redirect: redirectTo } })
    }

    const $ = ui.bindings({ startLogin, t })
    return () => (
      <div className="components-auth-ding-talk-oauth-section__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'outline',
              type: 'button',
              disabled: ctx.props.disabled,
              className: 'components-auth-ding-talk-oauth-section__action btn btn-secondary',
              onClick: $.startLogin,
            })}
          >
            {
              <svg
                {...ui.dom({
                  className: 'components-auth-ding-talk-oauth-section__icon icon',
                  viewBox: '0 0 24 24',
                  xmlns: 'http://www.w3.org/2000/svg',
                  width: '20',
                  height: '20',
                  'aria-hidden': 'true',
                  style: 'flex-shrink: 0',
                })}
              >
                {<circle {...ui.dom({ cx: '12', cy: '12', r: '12', fill: '#1677FF' })} />}
                {
                  <text
                    {...ui.dom({
                      x: '12',
                      y: '17',
                      fontFamily: 'sans-serif',
                      fontSize: '13',
                      fontWeight: 'bold',
                      fill: 'white',
                      textAnchor: 'middle',
                    })}
                  >
                    {'D'}
                  </text>
                }
              </svg>
            }{' '}
            {ui.text($.t('auth.dingtalk.signIn'))}
          </LiquidButton>
        }
        {ctx.props.showDivider ? (
          <div className="components-auth-ding-talk-oauth-section__panel-2">
            {<div className="components-auth-ding-talk-oauth-section__panel-3" />}
            {
              <span className="components-auth-ding-talk-oauth-section__text">
                {ui.text($.t('auth.oauthOrContinue'))}
              </span>
            }
            {<div className="components-auth-ding-talk-oauth-section__panel-3" />}
          </div>
        ) : null}
      </div>
    )
  },
)
