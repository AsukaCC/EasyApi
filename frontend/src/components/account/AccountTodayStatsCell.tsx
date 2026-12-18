import { useI18n } from '@/i18n'
import type { WindowStats } from '@/types'
import { formatNumber, formatPoints, formatUSD } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('AccountTodayStatsCell', ['stats', 'loading', 'error'], [], [], (ctx) => {
  const props = ctx.defaults<{
    stats?: WindowStats | null
    loading?: boolean
    error?: string | null
  }>({
    stats: null,
    loading: false,
    error: null,
  })

  const { t } = useI18n()

  // Format large token numbers (e.g., 1234567 -> 1.23M)
  const formatTokens = (tokens: number): string => {
    if (tokens >= 1000000) {
      return `${(tokens / 1000000).toFixed(2)}M`
    } else if (tokens >= 1000) {
      return `${(tokens / 1000).toFixed(1)}K`
    }
    return tokens.toString()
  }

  const $ = ui.bindings({ props, t, formatNumber, formatTokens, formatUSD, formatPoints })
  return () => (
    <div>
      {$.props.loading && !$.props.stats ? (
        <div className="components-account-account-today-stats-cell__panel">
          {<div className="components-account-account-today-stats-cell__panel-2 loading-shimmer" />}
          {<div className="components-account-account-today-stats-cell__panel-3 loading-shimmer" />}
          {<div className="components-account-account-today-stats-cell__panel-4 loading-shimmer" />}
        </div>
      ) : $.props.error && !$.props.stats ? (
        <div className="components-account-account-today-stats-cell__panel-5">{ui.text($.props.error)}</div>
      ) : $.props.stats ? (
        <div className="components-account-account-today-stats-cell__panel-6">
          {
            <div className="components-account-account-today-stats-cell__panel-7">
              {
                <span className="components-account-account-today-stats-cell__text">
                  {ui.text($.t('admin.accounts.stats.requests'))}
                  {':'}
                </span>
              }
              {
                <span className="components-account-account-today-stats-cell__text-2">
                  {ui.text($.formatNumber($.props.stats.requests))}
                </span>
              }
            </div>
          }
          {
            <div className="components-account-account-today-stats-cell__panel-7">
              {
                <span className="components-account-account-today-stats-cell__text">
                  {ui.text($.t('admin.accounts.stats.tokens'))}
                  {':'}
                </span>
              }
              {
                <span className="components-account-account-today-stats-cell__text-2">
                  {ui.text($.formatTokens($.props.stats.tokens))}
                </span>
              }
            </div>
          }
          {
            <div className="components-account-account-today-stats-cell__panel-7">
              {
                <span className="components-account-account-today-stats-cell__text">
                  {ui.text($.t('usage.accountBilled'))}
                  {':'}
                </span>
              }
              {
                <span className="components-account-account-today-stats-cell__text-3">
                  {ui.text($.formatUSD($.props.stats.cost))}
                </span>
              }
            </div>
          }
          {$.props.stats.user_cost != null ? (
            <div className="components-account-account-today-stats-cell__panel-7">
              {
                <span className="components-account-account-today-stats-cell__text">
                  {ui.text($.t('usage.userBilled'))}
                  {':'}
                </span>
              }
              {
                <span className="components-account-account-today-stats-cell__text-2">
                  {ui.text($.formatPoints($.props.stats.user_cost))}
                </span>
              }
            </div>
          ) : null}
        </div>
      ) : (
        <div className="components-account-account-today-stats-cell__panel-8">{'-'}</div>
      )}
    </div>
  )
})
