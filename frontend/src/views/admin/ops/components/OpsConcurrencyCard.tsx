import { useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import {
  opsAPI, type AccountAvailability, type OpsAccountAvailabilityStatsResponse,
  type OpsConcurrencyStatsResponse, type OpsUserConcurrencyStatsResponse,
} from '@/api/admin/ops'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { useSample } from '../../gateway/useTraffic'
import { RuntimeAction } from './RuntimeControls'

interface Props {
  platformFilter: string
  groupIdFilter: string | null
  refreshToken: number
}

interface Row {
  key: string
  name: string
  context?: string
  active: number
  capacity: number
  load: number
  queued: number
  pool?: { available: number, total: number, limited: number, errors: number }
  account?: AccountAvailability
}

type Capacity = {
  load: OpsConcurrencyStatsResponse
  availability: OpsAccountAvailabilityStatsResponse
} | { users: OpsUserConcurrencyStatsResponse }

function duration(seconds = 0) {
  if (seconds < 60) return Math.max(0, Math.round(seconds)) + 's'
  return seconds < 3600 ? Math.floor(seconds / 60) + 'm' : Math.floor(seconds / 3600) + 'h'
}

function usage(entry?: { current_in_use: number, max_capacity: number, waiting_in_queue: number, load_percentage?: number }) {
  const active = entry?.current_in_use ?? 0
  const capacity = entry?.max_capacity ?? 0
  return {
    active, capacity,
    queued: entry?.waiting_in_queue ?? 0,
    load: Math.round(capacity > 0 ? active / capacity * 100 : entry?.load_percentage ?? 0),
  }
}

function rowsFor(data: Capacity, platform: string, group: string | null): Row[] {
  if ('users' in data) {
    return Object.entries(data.users.user ?? {}).map(([key, user]) => ({
      key, name: user.username || user.user_email || key,
      context: user.username ? user.user_email : undefined, ...usage(user),
    })).sort((a, b) => b.active - a.active || b.load - a.load)
  }

  const { load, availability } = data
  const rows: Row[] = []
  const dimension = group ? 'account' : platform ? 'group' : 'platform'
  const keys = new Set([...Object.keys(load[dimension] ?? {}), ...Object.keys(availability[dimension] ?? {})])
  for (const key of keys) {
    if (group) {
      const entry = load.account?.[key]
      const account = availability.account?.[key]
      if (entry?.group_id !== group && account?.group_id !== group) continue
      rows.push({
        key, name: entry?.account_name || account?.account_name || key,
        context: entry?.group_name || account?.group_name,
        account, ...usage(entry),
      })
    } else {
      const entry = load.group?.[key]
      const summary = availability.group?.[key]
      if (platform && entry?.platform !== platform && summary?.platform !== platform) continue
      const pool = platform ? summary : availability.platform?.[key]
      rows.push({
        key, name: platform ? entry?.group_name || summary?.group_name || key : key.toUpperCase(),
        context: platform ? platform.toUpperCase() : undefined,
        ...usage(platform ? entry : load.platform?.[key]),
        pool: {
          available: pool?.available_count ?? 0, total: pool?.total_accounts ?? 0,
          limited: pool?.rate_limit_count ?? 0, errors: pool?.error_count ?? 0,
        },
      })
    }
  }
  return rows.sort((a, b) => Number(!!b.account?.has_error) - Number(!!a.account?.has_error)
    || Number(!!b.account?.is_rate_limited) - Number(!!a.account?.is_rate_limited) || b.load - a.load)
}

const CapacityItem = observer(function CapacityItem({ row }: { row: Row }) {
  const { t } = useI18n()
  const { pool, account, load } = row
  const tone = load >= 90 ? 'text-destructive' : load >= 70 ? 'text-(--color-text-warning)'
    : load >= 50 ? 'text-primary' : 'text-(--color-text-success)'
  return (
    <li className="min-w-0 space-y-2 py-3 first:pt-0 last:pb-0">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <strong className="min-w-0 truncate font-semibold" title={row.name}>{row.name}</strong>
        {row.context && <span className="min-w-0 truncate text-xs text-muted-foreground" title={row.context}>{row.context}</span>}
        <span className="ml-auto whitespace-nowrap font-medium">{row.active} / {row.capacity}</span>
        <span className={'font-semibold ' + tone}>{load}%</span>
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-muted" aria-hidden="true">
        <div style={{ width: Math.max(0, Math.min(100, load)) + '%' }} className={'h-full rounded-full bg-current ' + tone} />
      </div>
      {(pool || account || row.queued > 0) && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          {pool && <>
            <span>{t('admin.ops.runtimeView.available')} {pool.available} / {pool.total}{pool.total > 0 && ' · ' + Math.round(100 * pool.available / pool.total) + '%'}</span>
            {pool.limited > 0 && <span className="text-(--color-text-warning)">{t('admin.ops.concurrency.rateLimited', { count: pool.limited })}</span>}
            {pool.errors > 0 && <span className="text-destructive">{t('admin.ops.concurrency.errorAccounts', { count: pool.errors })}</span>}
          </>}
          {account && (account.is_available
            ? <span className="text-(--color-text-success)">{t('admin.ops.accountAvailability.available')}</span>
            : <span className="text-destructive">{account.is_rate_limited ? duration(account.rate_limit_remaining_sec)
              : account.is_overloaded ? duration(account.overload_remaining_sec)
                : t(account.has_error ? 'admin.ops.accountAvailability.accountError' : 'admin.ops.accountAvailability.unavailable')}</span>)}
          {row.queued > 0 && <span>{t('admin.ops.concurrency.queued', { count: row.queued })}</span>}
        </div>
      )}
    </li>
  )
})

export default observer(function OpsConcurrencyCard({ platformFilter: platform, groupIdFilter: group, refreshToken }: Props) {
  const { t } = useI18n()
  const [users, setUsers] = useState(false)
  const [revision, setRevision] = useState(0)
  const key = users ? 'users' : JSON.stringify([platform, group])
  const result = useSample<Capacity>(key, refreshToken + revision, async signal => {
    if (users) return { users: await opsAPI.getUserConcurrencyStats({ signal }) }
    const [load, availability] = await Promise.all([
      opsAPI.getConcurrencyStats(platform, group, { signal }),
      opsAPI.getAccountAvailabilityStats(platform, group, { signal }),
    ])
    return { load, availability }
  })
  const data = result.value
  const disabled = result.disabled || (data && ('users' in data
    ? !data.users.enabled : !data.load.enabled || !data.availability.enabled))
  const rows = data && !disabled ? rowsFor(data, platform, group) : []
  const view = users ? 'byUser' : group ? 'byAccount' : platform ? 'byGroup' : 'byPlatform'

  return (
    <LiquidCard glass={false} className="min-w-0 gap-2.5 p-4 tabular-nums" data-testid="runtime-capacity">
      <div className="flex flex-wrap items-center gap-x-2">
        <h2 className="text-sm font-semibold">{t('admin.ops.runtimeView.capacity')}</h2>
        <span className="text-xs text-muted-foreground">{t('admin.ops.concurrency.' + view)} · {rows.length}</span>
        <div className="ml-auto flex items-center gap-1">
          <LiquidButton type="button" variant={users ? 'secondary' : 'ghost'} size="sm"
            aria-pressed={users} className="h-7 px-2 text-xs text-primary pointer-coarse:px-2"
            aria-label={t(users ? 'admin.ops.concurrency.switchToPlatform' : 'admin.ops.concurrency.switchToUser')}
            onClick={() => setUsers(!users)}>
            {t('admin.ops.concurrency.' + (users ? group ? 'byAccount' : platform ? 'byGroup' : 'byPlatform' : 'byUser'))}
          </LiquidButton>
          <RuntimeAction icon="refresh" label={t('admin.ops.runtimeView.capacity') + ' · ' + t('common.refresh')}
            disabled={result.pending} onClick={() => setRevision(n => n + 1)} />
        </div>
      </div>
      {result.failed && <p role="alert" className="text-xs text-destructive">{t('admin.ops.concurrency.loadFailed')}</p>}
      {disabled ? <p className="text-sm text-muted-foreground">{t('admin.ops.concurrency.disabledHint')}</p>
        : !data && result.pending ? <LoadingState variant="section" />
          : rows.length > 0 ? (
            <ul className="max-h-52 min-w-0 divide-y divide-border overflow-y-auto pr-1">
              {rows.map(row => <CapacityItem key={row.key} row={row} />)}
            </ul>
          ) : !result.failed && <p className="my-auto py-2 text-sm text-muted-foreground">{t('admin.ops.concurrency.empty')}</p>}
    </LiquidCard>
  )
})
