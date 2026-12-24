// Read-only availability from public settings. Configuration-dependent
// entries stay hidden until a successful response confirms they are ready.
import { useAppStore } from '@/stores/app'
import type { PublicSettings } from '@/types'
import { DEFAULT_INTERVAL_SECONDS } from '@/constants/channelMonitor'

export type FeatureFlagMode = 'opt-in' | 'opt-out'

export interface FeatureFlagDefinition {
  /** Public-settings key used for lookup. */
  readonly key: keyof PublicSettings
  /** Resolution mode when the key is missing/undefined. */
  readonly mode: FeatureFlagMode
  /** Short human label for logs and debug tooling. */
  readonly label: string
}

function defineFlag<K extends keyof PublicSettings>(
  def: { key: K; mode: FeatureFlagMode; label: string },
): FeatureFlagDefinition {
  return def
}

export const FeatureFlags = {
  channelMonitor: defineFlag({
    key: 'channel_monitor_enabled',
    mode: 'opt-out',
    label: 'Channel Monitor',
  }),
  availableChannels: defineFlag({
    key: 'available_channels_enabled',
    mode: 'opt-in',
    label: 'Available Channels',
  }),
  payment: defineFlag({
    key: 'payment_enabled',
    mode: 'opt-in',
    label: 'Payment',
  }),
  riskControl: defineFlag({
    key: 'risk_control_enabled',
    mode: 'opt-in',
    label: 'Risk Control',
  }),
  affiliate: defineFlag({
    key: 'affiliate_enabled',
    mode: 'opt-in',
    label: 'Affiliate',
  }),
  // Read-only: enabled by the deployment's MCP_PUBLIC_URL, not an admin toggle.
  mcp: defineFlag({
    key: 'mcp_enabled',
    mode: 'opt-in',
    label: 'MCP',
  }),
} as const

export type RegisteredFeatureFlag = keyof typeof FeatureFlags

/**
 * Read the current value of a flag, honoring the mode's fallback.
 * `true`  → the feature is enabled (menu/route should render).
 * `false` → the feature is disabled (menu/route should hide).
 */
export function isFeatureFlagEnabled(flag: FeatureFlagDefinition): boolean {
  const appStore = useAppStore()
  return resolveFeatureFlag(appStore.cachedPublicSettings, flag)
}

/**
 * Pure resolver behind `isFeatureFlagEnabled`. Use it when the caller already
 * holds a settings object (e.g. a store instance from `@/stores`) and should
 * not reach for `useAppStore` itself — keeps views testable without MobX.
 */
export function resolveFeatureFlag(
  settings: Partial<PublicSettings> | null | undefined,
  flag: FeatureFlagDefinition,
): boolean {
  const raw = settings?.[flag.key] as boolean | undefined
  if (typeof raw === 'boolean') return raw
  // Settings not yet loaded → fall back to the flag's declared mode:
  //   opt-out → visible by default, opt-in → hidden by default.
  return flag.mode === 'opt-out'
}

/**
 * Existing sidebar integrations can use a getter that returns
 * `false` to hide. Keeping the same contract lets callers swap in
 * registry-backed flags without changing AppSidebar's filter logic.
 */
export function makeSidebarFlag(flag: FeatureFlagDefinition): () => boolean {
  return () => isFeatureFlagEnabled(flag)
}

/** True when channel monitor feature flag is enabled. */
export function isChannelMonitorRouteEnabled(): boolean {
  return isFeatureFlagEnabled(FeatureFlags.channelMonitor)
}

export function getChannelMonitorRefreshIntervalSeconds(): number {
  const appStore = useAppStore()
  const configured = appStore.cachedPublicSettings?.channel_monitor_default_interval_seconds
  return configured && configured > 0 ? configured : DEFAULT_INTERVAL_SECONDS
}

/** Hide RPM/TPM on user-facing monitor (scale privacy). Admin always shows full metrics. */
export function isChannelMonitorThroughputHidden(): boolean {
  const appStore = useAppStore()
  return Boolean(appStore.cachedPublicSettings?.channel_monitor_hide_throughput)
}

/**
 * Show quota/balance snapshots on the user-facing monitor page
 * (channel_monitor_show_quota, default off). The backend strips
 * latest_quota server-side when the switch is off; this flag is
 * defense-in-depth only. Admin views always show quota.
 */
export function isChannelMonitorQuotaVisible(): boolean {
  const appStore = useAppStore()
  return appStore.cachedPublicSettings?.channel_monitor_show_quota === true
}

/** Hide the user ranking tab on user-facing monitor v2. Admin always keeps it. */
export function isChannelMonitorUserRankingHidden(): boolean {
  const appStore = useAppStore()
  return Boolean(appStore.cachedPublicSettings?.channel_monitor_hide_user_ranking)
}
