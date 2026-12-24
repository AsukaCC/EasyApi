import { apiClient } from '../client'

export interface PoolStatus {
  total: number
  available: number
  inactive: number
  errors: number
  cooldown: number
  enabled: boolean
  running: boolean
  finished_at: number | null
  inspected: number
  repaired: number
  failed: number
}

const endpoint = '/admin/accounts/monitor'

export async function getPoolStatus(signal?: AbortSignal) {
  const { data } = await apiClient.get<PoolStatus>(endpoint, { signal })
  return data
}

export async function setPoolInspection(enabled: boolean) {
  await apiClient.put(endpoint, { enabled })
}

export async function inspectPool() {
  await apiClient.post(endpoint)
}

export async function logoutAccounts(ids: string[]) {
  const { data } = await apiClient.post<{ success: number; failed_ids: string[] }>(
    '/admin/accounts/batch-logout', { account_ids: ids },
  )
  return data
}
