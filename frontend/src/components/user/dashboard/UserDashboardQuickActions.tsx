import { LiquidButton } from '@/components/liquid'
import { useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import './UserDashboardQuickActions.css'
import './UserDashboardQuickActions1.css'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardQuickActions', [], [], [], (_ctx) => {
  const router = useRouter()
  const { t } = useI18n()

  const actions = [
    {
      route: '/keys',
      icon: 'key',
      tone: 'blue',
      labelKey: 'dashboard.createApiKey',
      hintKey: 'dashboard.generateNewKey',
    },
    {
      route: '/usage',
      icon: 'chart',
      tone: 'green',
      labelKey: 'dashboard.viewUsage',
      hintKey: 'dashboard.checkDetailedLogs',
    },
    {
      route: '/redeem',
      icon: 'gift',
      tone: 'amber',
      labelKey: 'dashboard.redeemCode',
      hintKey: 'dashboard.addBalanceWithCode',
    },
  ] as const

  const $ = ui.bindings({ t, actions, router })
  return () => (
    <div data-s-d30caa10b="" className="card quick-actions">
      {
        <div data-s-d30caa10b="" className="quick-actions__header">
          {
            <h2 data-s-d30caa10b="" className="quick-actions__title">
              {ui.text($.t('dashboard.quickActions'))}
            </h2>
          }
        </div>
      }
      {
        <div data-s-d30caa10b="" className="quick-actions__list">
          {ui.list($.actions, (action) => (
            <LiquidButton
              key={action.route}
              {...ui.props({
                'data-s-d30caa10b': '',
                variant: 'ghost',
                type: 'button',
                className: ['quick-actions__item', `quick-actions__item--${action.tone}`],
                onClick: () => {
                  $.router.push(action.route)
                },
              })}
            >
              {
                <span data-s-d30caa10b="" className="quick-actions__icon-box">
                  {<Icon {...ui.props({ 'data-s-d30caa10b': '', name: action.icon, size: 'lg' })} />}
                </span>
              }
              {
                <span data-s-d30caa10b="" className="quick-actions__text">
                  {
                    <span data-s-d30caa10b="" className="quick-actions__label">
                      {ui.text($.t(action.labelKey))}
                    </span>
                  }
                  {
                    <span data-s-d30caa10b="" className="quick-actions__hint">
                      {ui.text($.t(action.hintKey))}
                    </span>
                  }
                </span>
              }
              {
                <Icon
                  {...ui.props({
                    'data-s-d30caa10b': '',
                    name: 'chevronRight',
                    size: 'md',
                    className: 'quick-actions__chevron',
                  })}
                />
              }
            </LiquidButton>
          ))}
        </div>
      }
    </div>
  )
})
