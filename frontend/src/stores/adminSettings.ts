import { defineStore } from '@/ui/state'
import { ref } from '@/ui/state'
import { clearAdminSettingsMemoryCache, settingsAPI, type SystemSettings } from '@/api/admin/settings'
import type { CustomMenuItem } from '@/types'

export const useAdminSettingsStore = defineStore('adminSettings', () => {
  const loaded = ref(false)
  const loading = ref(false)

  const readCachedBool = (key: string, defaultValue: boolean): boolean => {
    try {
      const raw = localStorage.getItem(key)
      if (raw === 'true') return true
      if (raw === 'false') return false
    } catch {
      // ignore localStorage failures
    }
    return defaultValue
  }

  const writeCachedBool = (key: string, value: boolean) => {
    try {
      localStorage.setItem(key, value ? 'true' : 'false')
    } catch {
      // ignore localStorage failures
    }
  }

  const readCachedString = (key: string, defaultValue: string): string => {
    try {
      const raw = localStorage.getItem(key)
      if (typeof raw === 'string' && raw.length > 0) return raw
    } catch {
      // ignore localStorage failures
    }
    return defaultValue
  }

  const writeCachedString = (key: string, value: string) => {
    try {
      localStorage.setItem(key, value)
    } catch {
      // ignore localStorage failures
    }
  }

  // Default open, but honor cached value to reduce UI flicker on first paint.
  const opsMonitoringEnabled = ref(readCachedBool('ops_monitoring_enabled_cached', true))
  const opsRealtimeMonitoringEnabled = ref(readCachedBool('ops_realtime_monitoring_enabled_cached', true))
  const opsQueryModeDefault = ref(readCachedString('ops_query_mode_default_cached', 'auto'))
  const paymentEnabled = ref(false)
  const availableChannelsEnabled = ref(false)
  const riskControlEnabled = ref(false)
  const affiliateEnabled = ref(false)
  const supportTicketsEnabled = ref(false)
  const customMenuItems = ref<CustomMenuItem[]>([])
  let fetchTask: Promise<void> | null = null
  let fetchGeneration = 0

  function loadSettings(force = false): Promise<SystemSettings> {
    return settingsAPI.getSettings(force ? { force: true } : undefined)
  }

  function invalidate(): void {
    fetchGeneration += 1
    fetchTask = null
    loaded.value = false
    loading.value = false
    clearAdminSettingsMemoryCache()
  }

  async function fetch(force = false): Promise<void> {
    if (loaded.value && !force) return
    if (!force && fetchTask) return fetchTask

    const generation = fetchGeneration
    loading.value = true
    const slot: { task?: Promise<void> } = {}
    slot.task = (async () => {
      try {
        await loadAndApply(force, generation)
        if (generation !== fetchGeneration) return
        loaded.value = true
      } catch (err) {
        if (generation !== fetchGeneration) return
        // Keep cached/default value: do not "flip" the UI based on a transient fetch failure.
        console.error('[adminSettings] Failed to fetch settings:', err)
      } finally {
        if (fetchTask === slot.task) {
          fetchTask = null
          loading.value = false
        }
      }
    })()
    fetchTask = slot.task
    return slot.task
  }

  async function loadAndApply(force: boolean, generation: number): Promise<void> {
      const settings = await loadSettings(force)
      if (generation !== fetchGeneration) return
      opsMonitoringEnabled.value = settings.ops_monitoring_enabled ?? true
      writeCachedBool('ops_monitoring_enabled_cached', opsMonitoringEnabled.value)

      opsRealtimeMonitoringEnabled.value = settings.ops_realtime_monitoring_enabled ?? true
      writeCachedBool('ops_realtime_monitoring_enabled_cached', opsRealtimeMonitoringEnabled.value)

      opsQueryModeDefault.value = settings.ops_query_mode_default || 'auto'
      writeCachedString('ops_query_mode_default_cached', opsQueryModeDefault.value)

      customMenuItems.value = Array.isArray(settings.custom_menu_items) ? settings.custom_menu_items : []

      paymentEnabled.value = settings.payment_enabled === true

      availableChannelsEnabled.value = settings.available_channels_enabled ?? false
      riskControlEnabled.value = settings.risk_control_enabled ?? false
      affiliateEnabled.value = settings.affiliate_enabled ?? false
      supportTicketsEnabled.value = settings.support_tickets_enabled ?? false
  }

  function setOpsMonitoringEnabledLocal(value: boolean) {
    opsMonitoringEnabled.value = value
    writeCachedBool('ops_monitoring_enabled_cached', value)
    loaded.value = true
  }

  function setOpsRealtimeMonitoringEnabledLocal(value: boolean) {
    opsRealtimeMonitoringEnabled.value = value
    writeCachedBool('ops_realtime_monitoring_enabled_cached', value)
    loaded.value = true
  }

  function setOpsQueryModeDefaultLocal(value: string) {
    opsQueryModeDefault.value = value || 'auto'
    writeCachedString('ops_query_mode_default_cached', opsQueryModeDefault.value)
    loaded.value = true
  }

  // Keep UI consistent if we learn that ops is disabled via feature-gated 404s.
  // (event is dispatched from the axios interceptor)
  let eventHandlerCleanup: (() => void) | null = null

  function initializeEventListeners() {
    if (eventHandlerCleanup) return

    try {
      const handler = () => {
        setOpsMonitoringEnabledLocal(false)
      }
      window.addEventListener('ops-monitoring-disabled', handler)
      eventHandlerCleanup = () => {
        window.removeEventListener('ops-monitoring-disabled', handler)
      }
    } catch {
      // ignore window access failures (SSR)
    }
  }

  if (typeof window !== 'undefined') {
    initializeEventListeners()
  }

  return {
    loaded,
    loading,
    opsMonitoringEnabled,
    opsRealtimeMonitoringEnabled,
    opsQueryModeDefault,
    paymentEnabled,
    availableChannelsEnabled,
    riskControlEnabled,
    affiliateEnabled,
    supportTicketsEnabled,
    customMenuItems,
    fetch,
    loadSettings,
    invalidate,
    setOpsMonitoringEnabledLocal,
    setOpsRealtimeMonitoringEnabledLocal,
    setOpsQueryModeDefaultLocal
  }
})
