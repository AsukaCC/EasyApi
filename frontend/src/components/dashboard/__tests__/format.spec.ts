import { expect, it } from 'vitest'
import { formatDashboardCost, trendTimeTicks } from '../format'

it('uses short time labels for the same day without rewriting the source timestamps', () => {
  const times = ['2026-12-24 03:00', '2026-12-24 22:00']
  const { callback } = trendTimeTicks(times)
  expect(times.map(callback)).toEqual(['03:00', '22:00'])
  expect(times[0]).toBe('2026-12-24 03:00')
})

it('distinguishes midnight across dates and keeps daily or custom labels readable', () => {
  const times = ['2026-12-31 23:00', '2027-01-01 00:00']
  const { callback } = trendTimeTicks(times)
  expect(times.map(callback)).toEqual(['12/31 23:00', '01/01 00:00'])
  expect(callback('2027-01-02')).toBe('01/02')
  expect(callback('custom')).toBe('custom')
  expect(trendTimeTicks([]).callback(42)).toBe('42')
})

it('retains dashboard USD precision for small amounts', () => {
  expect([undefined, 0.0006, 0.025, 6.07, 1500].map(formatDashboardCost))
    .toEqual(['0.0000', '0.0006', '0.025', '6.07', '1.50K'])
})
