import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { DashboardStat, TokenSummary } from '@/components/dashboard/DashboardStats'
import type { UserDashboardStats as UserStatsType } from '@/api/usage'
import { formatCompactNumber, formatPoints } from '@/utils/format'

type Props = {
  stats: UserStatsType
  balance: number
  bonus: number
  isSimple: boolean
}

export default observer(function UserDashboardStats({ stats, balance, bonus, isSimple }: Props) {
  const { t } = useI18n()
  return (
    <>
      <div className="home-stats grid gap-3" data-simple={isSimple}>
        {!isSimple && (
          <DashboardStat icon="points" label={t('dashboard.balance')} value={formatPoints(balance)}>
            {t('common.bonusBalance')} {formatPoints(bonus)}
          </DashboardStat>
        )}
        <DashboardStat icon="key" label={t('dashboard.apiKeys')} value={stats.total_api_keys.toLocaleString()}>
          <span className="size-1.5 rounded-full bg-emerald-500" />{stats.active_api_keys.toLocaleString()} {t('common.active')}
        </DashboardStat>
        <DashboardStat icon="bolt" label={t('dashboard.concurrency')}
          value={<>{stats.current_concurrency.toLocaleString()} <span className="text-base font-medium text-muted-foreground">/ {stats.concurrency.toLocaleString()}</span></>}>
          {t('dashboard.concurrencyUsage')}
        </DashboardStat>
        <DashboardStat icon="trendingUp" label={t('dashboard.performance')}
          value={<>{formatCompactNumber(stats.rpm)} <span className="text-sm font-medium text-muted-foreground">RPM</span></>}>
          {formatCompactNumber(stats.tpm)} TPM
        </DashboardStat>
      </div>
      <div className="home-tokens grid gap-3">
        <TokenSummary stats={stats} period="today" />
        <TokenSummary stats={stats} period="total" />
      </div>
    </>
  )
})
