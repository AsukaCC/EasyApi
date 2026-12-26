/**
 * Redeem code API endpoints
 * Handles redeem code redemption for users
 */

import { apiClient } from './client'
import type { BasePaginationResponse, RedeemCodeRequest } from '@/types'

export interface RedeemHistoryItem {
  id: string
  code: string
  type: string
  value: number
  status: string
  used_at: string | null
  created_at: string
  // Notes from admin for admin_balance/admin_concurrency types
  notes?: string
  // Subscription-specific fields
  group_id?: string
  validity_days?: number
  group?: {
    id: string
    name: string
  }
}

/**
 * Redeem a code
 * @param code - Redeem code string
 * @returns Redemption result with updated balance or concurrency
 */
export async function redeem(code: string): Promise<{
  message: string
  type: string
  value: number
  new_balance?: number
  new_concurrency?: number
}> {
  const payload: RedeemCodeRequest = { code }

  const { data } = await apiClient.post<{
    message: string
    type: string
    value: number
    new_balance?: number
    new_concurrency?: number
  }>('/redeem', payload)

  return data
}

/**
 * Get user's redemption history
 * @returns List of redeemed codes
 */
export async function getHistory(): Promise<RedeemHistoryItem[]> {
  const { data } = await apiClient.get<RedeemHistoryItem[]>('/redeem/history')
  return data
}

/** Request only personal redemptions. The unpaged API also includes account adjustments. */
export async function getHistoryPage(page: number, pageSize: number): Promise<BasePaginationResponse<RedeemHistoryItem>> {
  const { data } = await apiClient.get<BasePaginationResponse<RedeemHistoryItem>>('/redeem/history', {
    params: { page, page_size: pageSize },
  })
  return data
}

export const redeemAPI = {
  redeem,
  getHistory,
  getHistoryPage,
}

export default redeemAPI
