import { useI18n } from '@/i18n'
import type { TopUserPaymentStats } from '@/types/payment'

import * as ui from '@/ui/view'

export default ui.view('TopUsersLeaderboard', ['users'], [], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    users: Record<string, TopUserPaymentStats[]>
  }>()

  function rankClass(idx: number): string {
    if (idx === 0) return 'components-admin-payment-top-users-leaderboard__state'
    if (idx === 1) return 'components-admin-payment-top-users-leaderboard__state-2'
    if (idx === 2) return 'components-admin-payment-top-users-leaderboard__state-3'
    return 'components-admin-payment-top-users-leaderboard__state-4'
  }

  function hasUsers(usersByCurrency: Record<string, TopUserPaymentStats[]>): boolean {
    return Object.values(usersByCurrency).some((users) => users.length > 0)
  }

  function sortedUsers(
    usersByCurrency: Record<string, TopUserPaymentStats[]>,
  ): [string, TopUserPaymentStats[]][] {
    return Object.entries(usersByCurrency).sort(([left], [right]) => left.localeCompare(right))
  }

  function formatMoney(currency: string, amount: number): string {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(amount)
  }

  const $ = ui.bindings({ t, hasUsers, props, sortedUsers, rankClass, formatMoney })
  return () => (
    <div className="components-admin-payment-top-users-leaderboard__panel card">
      {
        <h3 className="components-admin-payment-top-users-leaderboard__heading">
          {ui.text($.t('payment.admin.topUsers'))}
        </h3>
      }
      {!$.hasUsers($.props.users) ? (
        <div className="components-admin-payment-top-users-leaderboard__panel-2">
          {ui.text($.t('payment.admin.noData'))}
        </div>
      ) : (
        <div className="components-admin-payment-top-users-leaderboard__panel-3">
          {ui.list($.sortedUsers($.props.users), ([currency, currencyUsers]) => (
            <div key={currency} className="components-admin-payment-top-users-leaderboard__panel-3">
              {
                <p className="components-admin-payment-top-users-leaderboard__description">
                  {ui.text(currency)}
                </p>
              }
              {ui.list(currencyUsers, (user, idx) => (
                <div key={user.user_id} className="components-admin-payment-top-users-leaderboard__panel-4">
                  {
                    <div className="components-admin-payment-top-users-leaderboard__panel-5">
                      {
                        <span
                          {...ui.dom({
                            className: [
                              'components-admin-payment-top-users-leaderboard__text-3',
                              $.rankClass(idx),
                            ],
                          })}
                        >
                          {ui.text(idx + 1)}
                        </span>
                      }
                      {
                        <span className="components-admin-payment-top-users-leaderboard__text">
                          {ui.text(user.email)}
                        </span>
                      }
                    </div>
                  }
                  {
                    <span className="components-admin-payment-top-users-leaderboard__text-2">
                      {ui.text($.formatMoney(currency, user.amount))}
                    </span>
                  }
                </div>
              ))}
            </div>
          ))}
        </div>
      )}
    </div>
  )
})
