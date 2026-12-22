import { apiClient } from '../client'

export interface PrivacyRule {
  enabled: boolean
  field: string
  action: string
  value: string
}

export interface OpenAIUpstream {
  revision: number
  identity: string
  user_agent: string
  originator: string
  version: string
  location_enabled: boolean
  country: string
  region: string
  city: string
  timezone: string
  country_mode: string
  custom_country: string
  residency: string
  routing_override: string
  max_age_ms: number
  idle_timeout_ms: number
  stream_idle_ms: number
  dial_timeout_ms: number
  guardian_review: boolean
  reset_lead_minutes: number
  reset_weekly: boolean
  weekly_remaining: number
  weekly_min_reset_days: number
  warmup_enabled: boolean
  warmup_cron: string
  warmup_model: string
  min_desktop: string
  min_cli: string
  privacy_enabled: boolean
  rules: PrivacyRule[]
}

const endpoint = '/admin/platform-gateway/openai'

type LocationDetection =
  | { status: 'detected', location: Pick<OpenAIUpstream, 'country' | 'region' | 'city' | 'timezone'> }
  | { status: 'conflict' | 'failed' }

export async function detectRequestLocation() {
  return (await apiClient.post<LocationDetection>(endpoint + '/location/detect', null, { timeout: 25000 })).data
}

export async function readUpstream() {
  return (await apiClient.get<OpenAIUpstream>(endpoint)).data
}

export async function saveUpstream(settings: OpenAIUpstream) {
  return (await apiClient.put<OpenAIUpstream>(endpoint, settings)).data
}
