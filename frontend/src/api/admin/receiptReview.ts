import { apiClient } from '@/api/client'

export type ReceiptState = 'sending' | 'metered' | 'settled'
export type ReceiptFilter = ReceiptState | 'pending'
export interface Receipt {
  request_id: string; state: ReceiptState; assessment: 'unconfirmed' | 'awaiting_settlement' | 'matched' | 'mismatch'
  created_at: string; measured_at: string | null; requested_model: string | null
  user_id: string; key_id: string; account_id: string
  input_tokens: number | null; output_tokens: number | null
  estimate: string; actual_cost: string | null; event_cost: string | null; wallet_debit: string | null
}
export async function reviewReceipts(params: {state?: ReceiptFilter; before?: string; request_id?: string}, signal: AbortSignal) {
  const {data} = await apiClient.get<{items: Receipt[]; next_cursor: string | null}>('/admin/usage/reconciliation', {params, signal})
  return data
}
