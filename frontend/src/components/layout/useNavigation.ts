import { useEffect, useState, useSyncExternalStore } from 'react'
import { adminSupportTicketsAPI, supportTicketsAPI } from '@/api/supportTickets'
import type { SupportTicketSummary } from '@/types/supportTicket'
import { useAppStore, useAuthStore, useAdminSettingsStore } from '@/stores'
import { FeatureFlags, isFeatureFlagEnabled } from '@/utils/featureFlags'
import { useI18n } from '@/i18n'
import { adminSections, personalSections } from './navigationItems'

function deviceLayout() {
  if (window.matchMedia('(width < 768px)').matches) return 'phone'
  if (window.matchMedia('(width < 1100px)').matches) return 'tablet'
  return 'desktop'
}

function onResize(update: () => void) {
  window.addEventListener('resize', update)
  return () => window.removeEventListener('resize', update)
}

export function useDeviceLayout() {
  return useSyncExternalStore(onResize, deviceLayout)
}

function useTicketSummary(userId: string | undefined, enabled: boolean, admin: boolean) {
  const [snapshot, setSnapshot] = useState<{ id: string; data: SupportTicketSummary } | null>(null)
  useEffect(() => {
    if (!enabled || !userId) return
    let version = 0
    function refresh() {
      const current = ++version
      const api = admin ? adminSupportTicketsAPI : supportTicketsAPI
      void api.summary().then(({ data }) => {
        if (userId && current === version) setSnapshot({ id: userId, data })
      }).catch(() => {
        // A temporary failure must not remove an already visible historical ticket inbox.
      })
    }
    refresh()
    window.addEventListener('support-tickets:updated', refresh)
    return () => {
      ++version
      window.removeEventListener('support-tickets:updated', refresh)
    }
  }, [userId, enabled, admin])
  return enabled && snapshot && snapshot.id === userId ? snapshot.data : null
}

export function useNavigation() {
  const { t } = useI18n()
  const auth = useAuthStore()
  const app = useAppStore()
  const settings = useAdminSettingsStore()
  const admin = auth.isAdmin
  const simple = auth.isSimpleMode
  const personal = admin || !app.backendModeEnabled
  const summary = useTicketSummary(auth.user?.id, personal && !simple, false)
  const managed = useTicketSummary(auth.user?.id, admin, true)
  const config = app.cachedPublicSettings

  useEffect(() => {
    if (admin) void settings.fetch()
  }, [admin, settings])

  return {
    personal: personal ? personalSections(t, {
      simple,
      tickets: summary,
      payment: isFeatureFlagEnabled(FeatureFlags.payment),
      affiliate: isFeatureFlagEnabled(FeatureFlags.affiliate),
      channels: auth.user?.has_available_channels === true && isFeatureFlagEnabled(FeatureFlags.availableChannels),
      support: config?.support_tickets_enabled,
      custom: config?.custom_menu_items ?? [],
    }) : [],
    admin: admin ? adminSections(t, {
      simple, payment: settings.paymentEnabled,
      affiliate: settings.affiliateEnabled, unread: managed?.unread ?? 0,
    }) : [],
    unread: { admin: managed?.unread ?? 0, personal: summary?.unread ?? 0 },
  }
}
