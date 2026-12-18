import apiClient from '../client'

export interface ModelFingerprintSnapshot {
  api_key_id?: string
  id: string
  model: string
  status: 'queued' | 'waiting' | 'running' | 'completed' | 'failed' | 'skipped' | 'cancelled'
  queue_reason?: 'workers_busy' | 'account_busy'
  sampling_mode: 'single_conversation' | 'independent'
  protocol?: FingerprintProtocol
  resolved_protocol?: FingerprintProtocol
  reasoning_effort?: string
  source?: 'manual' | 'scheduled'
  completed: number
  valid: number
  total: number
  started_at: string
  expires_at: string
  finished_at?: string
  error?: string
  result?: {
    models: { model: string; family: string; probability: number }[]
    families: { family: string; display_name: string; probability: number }[]
    revision: string
    unknown_probability?: number
    decision?: 'accept' | 'reject'
    accepted_model?: string
    reject_reason?: string
  }
}

// 'native' is assigned by the backend for OAuth / setup-token / Bedrock / Vertex
// accounts: they sample through the account's own transport instead of a JSON probe.
export type FingerprintProtocol = 'auto' | 'chat' | 'anthropic' | 'native'
export interface FingerprintOptions { api_key_id: string; model_id: string; protocol: FingerprintProtocol; reasoning_effort: string }
export interface FingerprintKey { id: string; name: string }
export interface FingerprintModel { id: string; display_name: string; reasoning_levels: string[] | null }
export interface FingerprintTimeWindow { start_hour: number; end_hour: number; timezone: string }
export interface FingerprintSchedule { enabled: boolean; options: FingerprintOptions; tests_per_day?: number; time_window?: FingerprintTimeWindow; next_run_at?: string }
export interface FingerprintHistory { items: ModelFingerprintSnapshot[]; total: number; page: number; page_size: number }

export function fingerprintDailyLimit(startHour: string, endHour: string) {
  return Math.min(144, (Number(endHour) - Number(startHour)) * 60)
}

export async function startModelFingerprint(id: string, model: string, options?: Omit<FingerprintOptions, 'model_id'>) {
  const { data } = await apiClient.post<ModelFingerprintSnapshot>(`/admin/accounts/${id}/model-fingerprint`, { model_id: model, ...options })
  return data
}

export async function getFingerprintKeys(id: string, search = '') {
  const { data } = await apiClient.get<FingerprintKey[]>(`/admin/accounts/${id}/model-fingerprint/api-keys`, { params: { search } })
  return data
}

export async function getFingerprintModels(id: string, apiKeyId: string, signal?: AbortSignal) {
  const { data } = await apiClient.get<FingerprintModel[]>(`/admin/accounts/${id}/model-fingerprint/models`, { params: { api_key_id: apiKeyId }, signal })
  return data
}
export async function getFingerprintHistory(id: string, page = 1) {
  const { data } = await apiClient.get<FingerprintHistory>(`/admin/accounts/${id}/model-fingerprint/history`, { params: { page, page_size: 10 } })
  return data
}
export async function getFingerprintSchedule(id: string) {
  const { data } = await apiClient.get<FingerprintSchedule>(`/admin/accounts/${id}/model-fingerprint/schedule`)
  return data
}
export async function setFingerprintSchedule(id: string, schedule: FingerprintSchedule) {
  const { data } = await apiClient.put<FingerprintSchedule>(`/admin/accounts/${id}/model-fingerprint/schedule`, schedule)
  return data
}

export async function getModelFingerprint(id: string, signal?: AbortSignal) {
  const { data } = await apiClient.get<ModelFingerprintSnapshot | null>(`/admin/accounts/${id}/model-fingerprint`, { signal })
  return data
}

export function isModelFingerprintPending(snapshot?: ModelFingerprintSnapshot | null) {
  return !!snapshot && ['queued', 'waiting', 'running'].includes(snapshot.status)
}

export async function cancelModelFingerprint(id: string, jobId: string) {
  const { data } = await apiClient.post<ModelFingerprintSnapshot>(`/admin/accounts/${id}/model-fingerprint/${jobId}/cancel`)
  return data
}

export function isFingerprintTextModel(model: string) {
  return model.trim() !== '' && !/image|imagine|video|audio|voice|tts|stt|whisper|realtime|embedding|rerank|moderation|dall-e|sora|veo|imagen/i.test(model)
}
