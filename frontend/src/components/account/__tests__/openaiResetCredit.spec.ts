import { describe, expect, it } from 'vitest'
import { resetCreditExtra, resetCreditOptions } from '../openaiResetCredit'

describe('OpenAI reset credit settings', () => {
  it('leaves old accounts disabled', () => {
    expect(resetCreditExtra(resetCreditOptions())).toEqual({ auto_reset_credit_enabled: false })
  })
  it('roundtrips percent thresholds without dropping the disabled window', () => {
    const options = { enabled: true, use5h: true, use7d: false, threshold5h: 80.5, threshold7d: 100 }
    const extra = resetCreditExtra(options)
    expect(extra.auto_reset_credit_5h_threshold).toBe(0.805)
    expect(resetCreditOptions(extra)).toEqual(options)
  })
})
