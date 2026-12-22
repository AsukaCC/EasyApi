import { describe, expect, it } from 'vitest'
import { resetCreditExtra, resetCreditOptions } from '../openaiResetCredit'

describe('OpenAI reset credit settings', () => {
  it('leaves old accounts disabled', () => {
    expect(resetCreditExtra(resetCreditOptions())).toEqual({ auto_reset_credit_enabled: false })
  })
  it('roundtrips weekly limits and distinguishes zero from inheritance', () => {
    const options = { enabled: true, use7d: false, weeklyRemaining: 19.5, leadMinutes: null, minResetDays: 0 }
    const extra = resetCreditExtra(options)
    expect(extra.auto_reset_credit_7d_threshold).toBe(0.805)
    expect(resetCreditOptions(extra)).toEqual(options)
  })
})
