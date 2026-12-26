import { LiquidBadge } from '@/components/liquid'
import type { Account } from '@/types'
import { dayjs } from '@/utils/datetime'
import { formatDateTime, formatRelativeTime } from '@/utils/format'
import { openAIPlanTypeKey, openAIPlanTypeLabel } from '@/utils/planType'

const tierColors: Record<string, string> = {
  free: 'bg-slate-500/15 text-slate-800 dark:text-slate-300',
  go: 'bg-teal-500/15 text-teal-800 dark:text-teal-300',
  plus: 'bg-blue-500/15 text-blue-800 dark:text-blue-300',
  prolite: 'bg-violet-500/15 text-violet-800 dark:text-violet-300',
  pro: 'bg-amber-500/15 text-amber-800 dark:text-amber-300',
  promax: 'bg-rose-500/15 text-rose-800 dark:text-rose-300',
  team: 'bg-emerald-500/15 text-emerald-800 dark:text-emerald-300',
  selfservebusinessusagebased: 'bg-green-500/15 text-green-800 dark:text-green-300',
  selfservebusinessprolite: 'bg-lime-500/15 text-lime-800 dark:text-lime-300',
  business: 'bg-cyan-500/15 text-cyan-800 dark:text-cyan-300',
  enterprise: 'bg-indigo-500/15 text-indigo-800 dark:text-indigo-300',
  ent26: 'bg-purple-500/15 text-purple-800 dark:text-purple-300',
  enterprisecbpusagebased: 'bg-sky-500/15 text-sky-800 dark:text-sky-300',
  enterprisecbpautomation: 'bg-fuchsia-500/15 text-fuchsia-800 dark:text-fuchsia-300',
  edu: 'bg-orange-500/15 text-orange-800 dark:text-orange-300',
  eduplus: 'bg-pink-500/15 text-pink-800 dark:text-pink-300',
  edupro: 'bg-red-500/15 text-red-800 dark:text-red-300',
  unknown: 'bg-zinc-500/15 text-zinc-800 dark:text-zinc-300',
}

export function SubscriptionTierBadge({ tier }: { tier: string }) {
  const color = tierColors[openAIPlanTypeKey(tier)] ?? tierColors.unknown
  return (
    <LiquidBadge size="sm" variant="secondary" className={color} title={tier}>
      {openAIPlanTypeLabel(tier) || tier}
    </LiquidBadge>
  )
}

export function AccountIdentity({ row }: { row: { name: string; subscription_tier?: string | null } }) {
  const tier = row.subscription_tier?.trim()
  return (
    <div className="account-list__identity">
      <div className="truncate font-semibold text-foreground" title={row.name}>{row.name}</div>
      {tier && <SubscriptionTierBadge tier={tier} />}
    </div>
  )
}

export function AccountConcurrency({ row }: { row: Account }) {
  return <span className="whitespace-nowrap tabular-nums">{row.current_concurrency ?? 0} / {row.concurrency}</span>
}

export function AccountLastUsed({ row }: { row: Account }) {
  return (
    <span title={row.last_used_at ? formatDateTime(row.last_used_at) : undefined}>
      {row.last_used_at ? formatRelativeTime(row.last_used_at) : '—'}
    </span>
  )
}

type AccountDisplayExpiry = number | string | null | undefined
const parseAccountExpiry = (value: AccountDisplayExpiry) => {
  if (!value) return null
  const parsed = typeof value === 'number' ? dayjs.unix(value) : dayjs(value)
  return parsed.isValid() ? parsed : null
}
const formatExpiresAt = (value: AccountDisplayExpiry) => {
  const parsed = parseAccountExpiry(value)
  if (!parsed) return '-'
  return parsed.format(typeof value === 'string' ? 'YYYY-MM-DD' : 'YYYY-MM-DD HH:mm')
}
type AccountExpiryState = 'none' | 'valid' | 'expiring' | 'expired'
export const getAccountExpiryState = (value: AccountDisplayExpiry): AccountExpiryState => {
  if (!value) return 'none'
  const expiresAt = parseAccountExpiry(value)
  if (!expiresAt) return 'none'
  const now = dayjs()
  if (!expiresAt.isAfter(now)) return 'expired'
  if (expiresAt.diff(now, 'day', true) <= 7) return 'expiring'
  return 'valid'
}

export function AccountDeadline({ row }: { row: Account }) {
  return (
    <span className={'whitespace-nowrap tabular-nums account-expiry--' + getAccountExpiryState(row.expires_at)}>
      {formatExpiresAt(row.expires_at)}
    </span>
  )
}
