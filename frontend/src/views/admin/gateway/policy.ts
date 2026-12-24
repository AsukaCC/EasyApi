import type { GatewayPolicy, Shift } from '@/api/admin/gateway'

export const newShift = (): Shift => ({
  accounts: [], groups: [], days: [1, 2, 3, 4, 5], start_minute: 540, end_minute: 1080,
})

export function formatMinute(minute: number) {
  if (!Number.isInteger(minute)) return ''
  return [Math.floor(minute / 60) % 24, minute % 60].map(part => String(part).padStart(2, '0')).join(':')
}

export function timeMinute(value: string, end = false) {
  if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(value)) return NaN
  const [hour, minute] = value.split(':').map(Number)
  const total = hour * 60 + minute
  return end && !total ? 1440 : total
}

const integer = (n: number, max: number, min = 0) => Number.isInteger(n) && min <= n && n <= max
const weight = (n: number) => Number.isFinite(n) && integer(n * 10, 100)

export function policyError(p: GatewayPolicy) {
  if (!integer(p.session_hours, 720, 1) || !integer(p.same_account_retries, 31) ||
    !integer(p.max_rotations, 31) || !integer(p.max_retry_after_seconds, 4294967295) ||
    !integer(p.key_rpm, 4294967295) || !integer(p.key_concurrency, 4294967295) ||
    !integer(p.tolerance_minutes, 1440)) return 'limits'
  if (p.weights.length !== 6 || !p.weights.every(weight) || !p.weights.some(Boolean) ||
    p.reset_windows.length !== 3 || !p.reset_windows.every(weight)) return 'weights'
  if (!p.timezone.trim()) return 'timezone'
  if (p.shifts.some(s => !s.days.length || s.days.some(d => !integer(d, 7, 1)) ||
    !integer(s.start_minute, 1439) || !integer(s.end_minute, 1440) || s.start_minute === s.end_minute ||
    !s.groups.length && !s.accounts.length)) return 'shifts'
  return null
}
