import { describe, expect, it } from 'vitest'
import { formatCNY, formatPointAmount, formatPoints, formatPointsFixed, formatUsagePoints, formatUSD } from '../format'

describe('platform point formatting', () => {
  it('uses two decimals by default and preserves explicit precision', () => {
    expect(formatPointAmount(1, 'en')).toBe('1.00')
    expect(formatPointAmount(1.2, 'en')).toBe('1.20')
    expect(formatPointAmount(1.23456789, 'en')).toBe('1.23')
    expect(formatPointsFixed(1.234567891, 8, 'en')).toBe('1.23456789 points')
  })

  it('rounds to two places and localizes the unit', () => {
    expect(formatPoints(12.340000, 'zh')).toBe('12.34 积分')
    expect(formatPoints(12.345600, 'en')).toBe('12.35 points')
  })

  it('keeps small charges visible in usage reports while leaving other balances unchanged', () => {
    expect(formatUsagePoints(0.000552, 'zh')).toBe('0.00055200 积分')
    expect(formatUsagePoints(-0.00000001, 'en')).toBe('-0.00000001 points')
    expect(formatUsagePoints(0, 'en')).toBe('0.00 points')
    expect(formatUsagePoints(0.01, 'zh')).toBe('0.01 积分')
    expect(formatUsagePoints(undefined, 'en')).toBe('0.00 points')
    expect(formatPoints(0.000552, 'en')).toBe('0.00 points')
  })

  it('normalizes missing and non-finite values to zero', () => {
    expect(formatPointAmount(undefined, 'en')).toBe('0.00')
    expect(formatPointAmount(Number.NaN, 'en')).toBe('0.00')
  })
})

describe('explicit money formatting', () => {
  it('keeps payment CNY separate from internal USD', () => {
    expect(formatCNY(10, 'zh')).toContain('10.00')
    expect(formatCNY(10, 'zh')).toContain('¥')
    expect(formatUSD(10, 'en')).toBe('$10.00')
  })
})
