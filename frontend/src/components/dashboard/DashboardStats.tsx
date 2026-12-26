import type { ComponentProps, ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { LiquidCard } from '@/components/liquid'
import { formatCompactNumber, formatUsagePoints } from '@/utils/format'
import './DashboardStats.css'

export function DashboardStat({ icon, label, value, children }: {
  icon: ComponentProps<typeof Icon>['name']
  label: string
  value: ReactNode
  children: ReactNode
}) {
  return (
    <LiquidCard glass={false} className="min-w-0 gap-2 p-3.5 sm:p-4">
      <div className="flex min-h-7 items-center gap-1.5 text-xs font-medium text-muted-foreground">
        <span className="grid size-7 shrink-0 place-items-center rounded-lg bg-primary/10 text-primary">
          <Icon name={icon} size="sm" />
        </span>
        {label}
      </div>
      <div className="break-words text-lg font-semibold tabular-nums sm:text-2xl">{value}</div>
      <div className="mt-auto flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground tabular-nums">
        {children}
      </div>
    </LiquidCard>
  )
}

type Period = 'today' | 'total'
type TokenField = 'input_tokens' | 'output_tokens' | 'cache_creation_tokens' | 'cache_read_tokens' | 'tokens' | 'requests' | 'actual_cost'
type TokenTotals = Record<`${Period}_${TokenField}`, number>

export const TokenSummary = observer(function TokenSummary({ stats, period, children }: {
  stats: TokenTotals
  period: Period
  children?: ReactNode
}) {
  const { t } = useI18n()
  const sections = [
    { name: 'input', value: stats[`${period}_input_tokens`], color: 'bg-primary' },
    { name: 'output', value: stats[`${period}_output_tokens`], color: 'bg-teal-500' },
    { name: 'cache', value: stats[`${period}_cache_creation_tokens`] + stats[`${period}_cache_read_tokens`], color: 'bg-violet-400' },
  ]
  const total = stats[`${period}_tokens`]
  return (
    <LiquidCard glass={false} className="min-w-0 gap-3 p-3.5 tabular-nums sm:p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-1.5">
        <h2 className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-sm font-medium">
          {t(period === 'today' ? 'dashboard.todayTokens' : 'dashboard.totalTokens')}
          <span className="text-xl font-semibold" title={total.toLocaleString()}>{formatCompactNumber(total)}</span>
        </h2>
        <span className="break-words text-xs text-muted-foreground">
          {t('dashboard.requests')} {stats[`${period}_requests`].toLocaleString()}
          {' · '}{formatUsagePoints(stats[`${period}_actual_cost`])}
        </span>
      </div>
      <div aria-hidden="true" className="flex h-1.5 overflow-hidden rounded-full bg-muted">
        {sections.map(item => (
          <span key={item.name} className={item.color} style={{ width: (total ? 100 * item.value / total : 0) + '%' }} />
        ))}
      </div>
      <dl className="flex flex-wrap justify-between gap-x-3 gap-y-1 text-xs">
        {sections.map(item => (
          <div className="inline-flex items-center gap-1.5" key={item.name}>
            <dt className="inline-flex items-center gap-1.5 text-muted-foreground">
              <span aria-hidden="true" className={'size-2 rounded-full ' + item.color} />{t('dashboard.' + item.name)}
            </dt>
            <dd className="font-medium" title={item.value.toLocaleString()}>{formatCompactNumber(item.value)}</dd>
          </div>
        ))}
      </dl>
      {children}
    </LiquidCard>
  )
})
