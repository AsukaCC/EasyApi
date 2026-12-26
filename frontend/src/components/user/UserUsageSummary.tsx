import { useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import type { UsageStatsResponse } from '@/types'
import { formatCompactNumber, formatUsagePoints } from '@/utils/format'

export default observer(function UserUsageSummary({ stats }: { stats: UsageStatsResponse }) {
  const { t } = useI18n()
  const [details, setDetails] = useState(false)
  const duration = stats.average_duration_ms
  const input = stats.total_input_tokens + stats.total_cache_creation_tokens + stats.total_cache_read_tokens
  const readRate = input > 0 ? stats.total_cache_read_tokens / input * 100 : 0
  const metrics = [
    { key: 'totalRequests', icon: 'document', value: stats.total_requests.toLocaleString() },
    { key: 'totalTokens', icon: 'cube', value: formatCompactNumber(stats.total_tokens) },
    { key: 'totalCost', icon: 'points', value: formatUsagePoints(stats.total_actual_cost) },
    { key: 'avgDuration', icon: 'clock', value: duration < 1000 ? duration.toFixed(0) + ' ms' : (duration / 1000).toFixed(2) + ' s' },
  ] as const
  return (
    <div className="space-y-2.5">
      <dl className="grid grid-cols-2 gap-2 tabular-nums md:grid-cols-4">
        {metrics.map(({ key, icon, value }) => (
          <div key={key} className="min-w-0 rounded-xl bg-muted/60 px-3 py-2.5 sm:px-4">
            <dt className="flex min-h-6 items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <Icon name={icon} size="sm" className="shrink-0 text-primary" />
              {t('usage.' + key)}
              {key === 'totalTokens' && (
                <LiquidButton type="button" variant="ghost" size="icon-xs" className="-my-1"
                  aria-controls="usage-tokens" aria-expanded={details} aria-label={t('usage.tokenDetails')}
                  title={t('usage.tokenDetails')} onClick={() => setDetails(!details)}>
                  <Icon name={details ? 'chevronUp' : 'infoCircle'} size="sm" />
                </LiquidButton>
              )}
            </dt>
            <dd className="mt-0.5 break-words text-base font-semibold sm:text-xl">{value}</dd>
            {key === 'totalCost' && (
              <dd className="mt-1 text-xs text-muted-foreground">
                {t('usage.standardCost')} <s>{stats.total_cost.toFixed(4)}</s>
              </dd>
            )}
            {key === 'totalTokens' && (
              <dd className="mt-1 flex flex-wrap gap-x-2 text-xs text-muted-foreground">
                <span>{t('usage.in')} {formatCompactNumber(stats.total_input_tokens)}</span>
                <span>{t('usage.out')} {formatCompactNumber(stats.total_output_tokens)}</span>
                <span>{t('usage.cacheTotal')} {formatCompactNumber(stats.total_cache_tokens)}</span>
              </dd>
            )}
          </div>
        ))}
      </dl>
      <div id="usage-tokens" hidden={!details}>
        <dl className="flex flex-wrap gap-x-5 gap-y-2 px-2 text-xs tabular-nums">
          {[
            ['totalTokens', stats.total_tokens.toLocaleString()],
            ['cacheCreationTokensLabel', stats.total_cache_creation_tokens.toLocaleString()],
            ['cacheReadTokensLabel', stats.total_cache_read_tokens.toLocaleString()],
            ['cacheReadRatio', readRate.toFixed(2) + '%'],
          ].map(([key, value]) => (
            <div key={key} className="flex gap-1.5">
              <dt className="text-muted-foreground">{t('usage.' + key)}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  )
})
