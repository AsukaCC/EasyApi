import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const srcRoot = resolve(__dirname, '../../..')

function read(path: string): string {
  return readFileSync(resolve(srcRoot, path), 'utf8').replaceAll('$.', '')
}

describe('payment unit display boundaries', () => {
  it('labels recharge input as CNY instead of USD', () => {
    const source = read('components/payment/AmountInput.tsx')
    expect(source).toContain('¥')
    expect(source).not.toMatch(/>\s*\$\s*</)
  })

  it('keeps the recharge conversion and all amount components visible at zero', () => {
    const source = read('views/user/PaymentView.tsx')
    expect(source).toMatch(/t\('payment\.rechargeRatePreview',\s*\{\s*currency:\s*selectedCurrency,?\s*\}\)/)
    expect(source).toContain("t('payment.rechargePrincipal')")
    expect(source).toContain("t('payment.basePoints')")
    expect(source).toContain("t('payment.bonusPoints')")
    expect(source).toContain("t('payment.creditedPoints')")
    expect(source).not.toMatch(/<div v-if="feeRate > 0"[^>]*>[\s\S]*?t\('payment\.fee'\)/)
    expect(source).not.toMatch(/<div v-if="rechargeBonusPoints > 0"[^>]*>[\s\S]*?t\('payment\.bonusPoints'\)/)
  })

  it.each([
    'views/user/PaymentResultView.tsx',
    'components/payment/OrderTable.tsx',
  ])('%s displays credited amounts as points and payments as CNY', (path) => {
    const source = read(path)
    expect(source).toContain('formatPoints')
    expect(source).toContain('formatCNY')
    expect(source).not.toContain("currencySymbol('USD')")
  })

  it('keeps legacy admin order points and CNY fields separate', () => {
    const source = read('views/admin/orders/AdminOrdersView.tsx')
    expect(source).toContain('formatPoints(orderPoints(selectedOrder))')
    expect(source).toContain('formatCNY(selectedOrder.pay_amount)')
    expect(source).toContain('formatCNY(selectedOrder.refund_amount)')
    expect(source).not.toContain("currencySymbol('USD')")
  })
})
