/**
 * Admin Dashboard API endpoints
 * Provides system-wide statistics and metrics
 */

import { apiClient } from '../client'
import type {
  DashboardStats,
  TrendDataPoint,
  ModelStat,
  GroupStat,
  ApiKeyUsageTrendPoint,
  UserUsageTrendPoint,
  UserSpendingRankingResponse,
  UserBreakdownItem,
  UsageRequestType
} from '@/types'

export type DashboardUsageRoleScope = import('./usage').AdminUsageRoleScope

/**
 * Get dashboard statistics
 * @returns Dashboard statistics including users, keys, accounts, and token usage
 */
export async function getStats(): Promise<DashboardStats> {
  const { data } = await apiClient.get<DashboardStats>('/admin/dashboard/stats')
  return data
}

export interface AccountWeeklyQuotaSnapshot {
  known: boolean
  used_percent: number
  remaining_percent: number
  used_points: number
  estimated_total_points: number
  estimated_remaining_points: number
  window_start?: string
  window_end?: string
  reset_at?: string
  observed_at?: string
  source?: string
  expired?: boolean
}

export interface AccountQuotaAccount {
  id: string
  name: string
  platform: string
  status: string
  schedulable: boolean
  weekly: AccountWeeklyQuotaSnapshot
  rate_limited: boolean
  rate_limit_reset_at?: string
  model_rate_limit_count?: number
  state: 'available' | 'rate_limited' | 'temporarily_unavailable' | 'unknown'
}

export interface AccountQuotaAggregate {
  enabled_account_count: number
  known_account_count: number
  unknown_account_count: number
  rate_limited_count: number
  estimated_total_points: number
  used_points: number
  available_points: number
  rate_limited_points: number
  available_percent: number
  rate_limited_percent: number
  used_percent: number
  coverage_complete: boolean
}

export interface AccountQuotaGroup {
  id: string
  name: string
  summary: AccountQuotaAggregate
}

export interface AccountQuotaPlatform {
  platform: string
  summary: AccountQuotaAggregate
  groups: AccountQuotaGroup[]
}

export interface AccountQuotaDashboard {
  generated_at: string
  latest_observed_at?: string
  platforms: AccountQuotaPlatform[]
}

export async function getAccountQuotas(): Promise<AccountQuotaDashboard> {
  const { data } = await apiClient.get<AccountQuotaDashboard>('/admin/dashboard/account-quotas')
  return data
}

export async function getAccountQuotaAccounts(params: {
  platform: string
  group_id: string
  offset?: number
  limit?: number
}): Promise<{ accounts: AccountQuotaAccount[]; total: number; offset: number; limit: number }> {
  const { data } = await apiClient.get('/admin/dashboard/account-quotas/accounts', { params })
  return data
}

/**
 * Get real-time metrics
 * @returns Real-time system metrics
 */
export interface DashboardRealtimeMetrics {
  active_requests: number
  requests_per_minute: number
  average_response_time: number
  error_rate: number
  ws_pool_connections: number
  ws_pool_max_connections: number
}

export async function getRealtimeMetrics(signal?: AbortSignal): Promise<DashboardRealtimeMetrics> {
  const { data } = await apiClient.get<DashboardRealtimeMetrics>('/admin/dashboard/realtime', { signal })
  return data
}

export interface TrendParams {
	scope?: DashboardUsageRoleScope
  start_date?: string
  end_date?: string
  timezone?: string
  granularity?: 'day' | 'hour'
  user_id?: string
  api_key_id?: string
  model?: string
  account_id?: string
  group_id?: string
  request_type?: UsageRequestType
  stream?: boolean
  native_compaction_v2?: boolean | null
  billing_type?: number | null
  billing_mode?: string | null
  upstream_model_mismatch?: boolean
}

export interface TrendResponse {
  trend: TrendDataPoint[]
  start_date: string
  end_date: string
  granularity: string
}

/**
 * Get usage trend data
 * @param params - Query parameters for filtering
 * @returns Usage trend data
 */
export async function getUsageTrend(params?: TrendParams): Promise<TrendResponse> {
  const { data } = await apiClient.get<TrendResponse>('/admin/dashboard/trend', { params })
  return data
}

export interface ModelStatsParams {
	scope?: DashboardUsageRoleScope
  start_date?: string
  end_date?: string
  user_id?: string
  api_key_id?: string
  model?: string
  model_source?: 'requested' | 'upstream' | 'mapping'
  account_id?: string
  group_id?: string
  request_type?: UsageRequestType
  stream?: boolean
  native_compaction_v2?: boolean | null
  billing_type?: number | null
  billing_mode?: string | null
  upstream_model_mismatch?: boolean
}

export interface ModelStatsResponse {
  models: ModelStat[]
  start_date: string
  end_date: string
}

/**
 * Get model usage statistics
 * @param params - Query parameters for filtering
 * @returns Model usage statistics
 */
export async function getModelStats(params?: ModelStatsParams): Promise<ModelStatsResponse> {
  const { data } = await apiClient.get<ModelStatsResponse>('/admin/dashboard/models', { params })
  return data
}

export interface GroupStatsParams {
	scope?: DashboardUsageRoleScope
  start_date?: string
  end_date?: string
  user_id?: string
  api_key_id?: string
  account_id?: string
  group_id?: string
  request_type?: UsageRequestType
  stream?: boolean
  native_compaction_v2?: boolean | null
  billing_type?: number | null
  billing_mode?: string | null
  upstream_model_mismatch?: boolean
}

export interface GroupStatsResponse {
  groups: GroupStat[]
  start_date: string
  end_date: string
}

export interface DashboardSnapshotV2Params extends TrendParams {
  include_stats?: boolean
  include_trend?: boolean
  include_model_stats?: boolean
  include_group_stats?: boolean
  include_users_trend?: boolean
  users_trend_limit?: number
}

export interface DashboardSnapshotV2Stats extends DashboardStats {
  uptime: number
}

export interface DashboardSnapshotV2Response {
  generated_at: string
  start_date: string
  end_date: string
  granularity: string
  stats?: DashboardSnapshotV2Stats
  trend?: TrendDataPoint[]
  models?: ModelStat[]
  groups?: GroupStat[]
  users_trend?: UserUsageTrendPoint[]
}

/**
 * Get group usage statistics
 * @param params - Query parameters for filtering
 * @returns Group usage statistics
 */
export async function getGroupStats(params?: GroupStatsParams): Promise<GroupStatsResponse> {
  const { data } = await apiClient.get<GroupStatsResponse>('/admin/dashboard/groups', { params })
  return data
}

export interface UserBreakdownParams {
	scope?: DashboardUsageRoleScope
  start_date?: string
  end_date?: string
  group_id?: string
  model?: string
  model_source?: 'requested' | 'upstream' | 'mapping'
  endpoint?: string
  endpoint_type?: 'inbound' | 'upstream' | 'path'
  limit?: number
  // Sort column for the ranking (allowlisted server-side; falls back to actual_cost)
  sort_by?: 'total_tokens' | 'input_tokens' | 'output_tokens' | 'cache_tokens' | 'requests' | 'cost' | 'actual_cost'
  // Additional filter conditions
  user_id?: string
  api_key_id?: string
  account_id?: string
  request_type?: UsageRequestType
  stream?: boolean
  native_compaction_v2?: boolean | null
  billing_type?: number | null
  billing_mode?: string | null
}

export interface UserBreakdownResponse {
  users: UserBreakdownItem[]
  start_date: string
  end_date: string
}

export async function getUserBreakdown(params: UserBreakdownParams): Promise<UserBreakdownResponse> {
  const { data } = await apiClient.get<UserBreakdownResponse>('/admin/dashboard/user-breakdown', {
    params
  })
  return data
}

/**
 * Get dashboard snapshot v2 (aggregated response for heavy admin pages).
 */
export async function getSnapshotV2(params?: DashboardSnapshotV2Params): Promise<DashboardSnapshotV2Response> {
  const { data } = await apiClient.get<DashboardSnapshotV2Response>('/admin/dashboard/snapshot-v2', {
    params
  })
  return data
}

export interface ApiKeyTrendParams extends TrendParams {
  limit?: number
}

export interface ApiKeyTrendResponse {
  trend: ApiKeyUsageTrendPoint[]
  start_date: string
  end_date: string
  granularity: string
}

/**
 * Get API key usage trend data
 * @param params - Query parameters for filtering
 * @returns API key usage trend data
 */
export async function getApiKeyUsageTrend(
  params?: ApiKeyTrendParams
): Promise<ApiKeyTrendResponse> {
  const { data } = await apiClient.get<ApiKeyTrendResponse>('/admin/dashboard/api-keys-trend', {
    params
  })
  return data
}

export interface UserTrendParams extends TrendParams {
  limit?: number
  metric?: 'tokens' | 'actual_cost'
}

export interface UserTrendResponse {
  trend: UserUsageTrendPoint[]
  start_date: string
  end_date: string
  granularity: string
  metric: 'tokens' | 'actual_cost'
}

export interface UserSpendingRankingParams
  extends Pick<TrendParams, 'start_date' | 'end_date' | 'timezone'> {
	scope?: DashboardUsageRoleScope
  limit?: number
}

/**
 * Get user usage trend data
 * @param params - Query parameters for filtering
 * @returns User usage trend data
 */
export async function getUserUsageTrend(params?: UserTrendParams): Promise<UserTrendResponse> {
  const { data } = await apiClient.get<UserTrendResponse>('/admin/dashboard/users-trend', {
    params
  })
  return data
}

/**
 * Get user spending ranking data
 * @param params - Query parameters for filtering
 * @returns User spending ranking data
 */
export async function getUserSpendingRanking(
  params?: UserSpendingRankingParams
): Promise<UserSpendingRankingResponse> {
  const { data } = await apiClient.get<UserSpendingRankingResponse>('/admin/dashboard/users-ranking', {
    params
  })
  return data
}

export interface PlatformUsage {
  platform: string
  today_actual_cost: number
  total_actual_cost: number
}

export interface BatchUserUsageStats {
  user_id: string
  today_actual_cost: number
  total_actual_cost: number
  by_platform?: PlatformUsage[]
}

export interface BatchUsersUsageResponse {
  stats: Record<string, BatchUserUsageStats>
}

/**
 * Get batch usage stats for multiple users
 * @param userIds - Array of user IDs
 * @returns Usage stats map keyed by user ID
 */
export async function getBatchUsersUsage(userIds: string[]): Promise<BatchUsersUsageResponse> {
  const { data } = await apiClient.post<BatchUsersUsageResponse>('/admin/dashboard/users-usage', {
    user_ids: userIds
  })
  return data
}

export interface BatchApiKeyUsageStats {
  api_key_id: string
  today_actual_cost: number
  total_actual_cost: number
}

export interface BatchApiKeysUsageResponse {
  stats: Record<string, BatchApiKeyUsageStats>
}

/**
 * Get batch usage stats for multiple API keys
 * @param apiKeyIds - Array of API key IDs
 * @returns Usage stats map keyed by API key ID
 */
export async function getBatchApiKeysUsage(
  apiKeyIds: string[]
): Promise<BatchApiKeysUsageResponse> {
  const { data } = await apiClient.post<BatchApiKeysUsageResponse>(
    '/admin/dashboard/api-keys-usage',
    {
      api_key_ids: apiKeyIds
    }
  )
  return data
}

export const dashboardAPI = {
  getStats,
  getRealtimeMetrics,
  getUsageTrend,
  getModelStats,
  getGroupStats,
  getSnapshotV2,
  getApiKeyUsageTrend,
  getUserUsageTrend,
  getUserSpendingRanking,
  getBatchUsersUsage,
  getBatchApiKeysUsage,
  getAccountQuotas,
  getAccountQuotaAccounts
}

export default dashboardAPI
