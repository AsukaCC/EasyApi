function numeric(value: unknown) {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

export function resetCreditOptions(extra?: Record<string, unknown> | null) {
  const used = numeric(extra?.auto_reset_credit_7d_threshold)
  return {
    enabled: extra?.auto_reset_credit_enabled === true,
    use7d: extra?.auto_reset_credit_7d_disabled !== true,
    leadMinutes: numeric(extra?.auto_reset_credit_lead_minutes),
    weeklyRemaining: used === null ? null : Number(((1 - used) * 100).toFixed(6)),
    minResetDays: numeric(extra?.auto_reset_credit_7d_min_reset_days),
  }
}

export type ResetCreditOptions = ReturnType<typeof resetCreditOptions>

export function resetCreditExtra(options: ResetCreditOptions) {
  if (!options.enabled) return { auto_reset_credit_enabled: false }
  return {
    auto_reset_credit_enabled: true,
    auto_reset_credit_7d_disabled: !options.use7d,
    auto_reset_credit_lead_minutes: options.leadMinutes,
    auto_reset_credit_7d_min_reset_days: options.minResetDays,
    auto_reset_credit_7d_threshold: options.weeklyRemaining === null
      ? null
      : Number(((100 - options.weeklyRemaining) / 100).toFixed(8)),
  }
}

export function weeklyResetOptions(copy: (zh: string, en: string) => string) {
  return [
    { value: '0', label: copy('不限制', 'No minimum') },
    ...[1, 2, 3, 4, 5, 6].map(days => ({
      value: String(days),
      label: copy(`至少 ${days} 天`, days === 1 ? 'At least 1 day' : `At least ${days} days`),
    })),
    // Keep the label for previously saved values without offering it for selection.
    { value: '7', label: copy('至少 7 天', 'At least 7 days'), hidden: true },
  ]
}
