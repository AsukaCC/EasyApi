export function resetCreditOptions(extra?: Record<string, unknown> | null) {
  const threshold = (value: unknown) => typeof value === 'number' ? Number((value * 100).toFixed(3)) : 100
  return {
    enabled: extra?.auto_reset_credit_enabled === true,
    use5h: extra?.auto_reset_credit_5h_disabled !== true,
    use7d: extra?.auto_reset_credit_7d_disabled !== true,
    threshold5h: threshold(extra?.auto_reset_credit_5h_threshold),
    threshold7d: threshold(extra?.auto_reset_credit_7d_threshold)
  }
}

export type ResetCreditOptions = ReturnType<typeof resetCreditOptions>

export function resetCreditExtra(options: ResetCreditOptions) {
  if (!options.enabled) return { auto_reset_credit_enabled: false }
  return {
    auto_reset_credit_enabled: true,
    auto_reset_credit_5h_disabled: !options.use5h,
    auto_reset_credit_7d_disabled: !options.use7d,
    auto_reset_credit_5h_threshold: options.threshold5h / 100,
    auto_reset_credit_7d_threshold: options.threshold7d / 100
  }
}
