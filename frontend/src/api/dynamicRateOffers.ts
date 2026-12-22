import { apiClient } from './client'
import type { DynamicRateOffer } from '@/types'

export async function getDynamicRateOffers(): Promise<DynamicRateOffer[]> {
  const { data } = await apiClient.get<DynamicRateOffer[]>('/user/dynamic-rate-offers')
  return Array.isArray(data) ? data : []
}
