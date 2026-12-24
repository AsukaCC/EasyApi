import LoadingState from '@/components/common/LoadingState'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { UserBreakdownItem } from '@/types'
import { formatUsagePoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('UserBreakdownSubTable', ['items', 'loading'], [], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.defaults<{
    items: UserBreakdownItem[]
    loading?: boolean
    showAccountCost?: boolean
  }>({
    loading: false,
    showAccountCost: true,
  })

  const showAccountCost = computed(() => props.showAccountCost)

  const formatTokens = (value: number): string => {
    if (value >= 1_000_000_000) return `${(value / 1_000_000_000).toFixed(2)}B`
    if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(2)}M`
    if (value >= 1_000) return `${(value / 1_000).toFixed(2)}K`
    return value.toLocaleString()
  }

  const formatCost = (value: number | undefined | null): string => {
    if (value == null) return '0.0000'
    if (value >= 1000) return (value / 1000).toFixed(2) + 'K'
    if (value >= 1) return value.toFixed(2)
    if (value >= 0.01) return value.toFixed(3)
    return value.toFixed(4)
  }

  const $ = ui.bindings({ t, formatTokens, formatUsagePoints, formatCost, showAccountCost })
  return () => (
    <div className="components-charts-user-breakdown-sub-table__panel">
      {ctx.props.loading ? (
        <LoadingState
          {...ui.props({
            variant: 'section',
            className: 'components-charts-user-breakdown-sub-table__panel-2',
          })}
        />
      ) : ctx.props.items.length === 0 ? (
        <div className="components-charts-user-breakdown-sub-table__panel-3">
          {ui.text($.t('admin.dashboard.noDataAvailable'))}
        </div>
      ) : (
        <table className="components-charts-user-breakdown-sub-table__table">
          {
            <tbody>
              {ui.list(ctx.props.items, (user) => (
                <tr key={user.user_id} className="components-charts-user-breakdown-sub-table__row">
                  {
                    <td
                      {...ui.dom({
                        className: 'components-charts-user-breakdown-sub-table__cell',
                        title: user.email,
                      })}
                    >
                      {ui.text(user.email || `User #${user.user_id}`)}
                    </td>
                  }
                  {
                    <td className="components-charts-user-breakdown-sub-table__cell-2">
                      {ui.text(user.requests.toLocaleString())}
                    </td>
                  }
                  {
                    <td className="components-charts-user-breakdown-sub-table__cell-2">
                      {ui.text($.formatTokens(user.total_tokens))}
                    </td>
                  }
                  {
                    <td className="components-charts-user-breakdown-sub-table__cell-3">
                      {ui.text($.formatUsagePoints(user.actual_cost))}
                    </td>
                  }
                  {$.showAccountCost ? (
                    <td className="components-charts-user-breakdown-sub-table__cell-4">
                      {' $'}
                      {ui.text($.formatCost(user.account_cost))}
                    </td>
                  ) : null}
                  {
                    <td className="components-charts-user-breakdown-sub-table__cell-5">
                      {' $'}
                      {ui.text($.formatCost(user.cost))}
                    </td>
                  }
                </tr>
              ))}
            </tbody>
          }
        </table>
      )}
    </div>
  )
})
