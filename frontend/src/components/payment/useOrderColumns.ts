import type { Column } from '@/components/common/types'
import { useListColumns } from '@/composables/useListColumns'
import { useI18n } from '@/i18n'

export function useOrderColumns(showUser: boolean) {
  const { t } = useI18n()
  return useListColumns<Column>(showUser ? 'admin-orders' : 'my-orders', () => {
    const cols: Column[] = [
      { key: 'id', label: t('payment.orders.orderId') },
      { key: 'out_trade_no', label: t('payment.orders.orderNo') },
    ]
    if (showUser) {
      cols.push({ key: 'user_email', label: t('payment.admin.colUser') })
    }
    cols.push(
      { key: 'pay_amount', label: t('payment.orders.payAmount') },
      { key: 'payment_type', label: t('payment.orders.paymentMethod') },
      { key: 'status', label: t('payment.orders.status') },
      { key: 'created_at', label: t('payment.orders.createdAt') },
      { key: 'actions', label: t('common.actions') },
    )
    return cols
  })
}
