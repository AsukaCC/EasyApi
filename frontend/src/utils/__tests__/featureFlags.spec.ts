import { describe, it, expect, beforeEach, vi } from 'vitest'
import { resetStores } from '@/ui/state'
import { useAppStore } from '@/stores/app'
import { FeatureFlags, isFeatureFlagEnabled, makeSidebarFlag, resolveFeatureFlag } from '@/utils/featureFlags'
import type { PublicSettings } from '@/types'

vi.mock('@/api/admin/system', () => ({
  checkUpdates: vi.fn(),
}))

vi.mock('@/api/auth', () => ({
  getPublicSettings: vi.fn(),
}))

describe('FeatureFlags.payment', () => {
  beforeEach(() => {
    resetStores()
    delete (window as any).__APP_CONFIG__
  })

  it('does not restore the retired subscription navigation flag', () => {
    expect(FeatureFlags).not.toHaveProperty('subscription')
  })

  it('keeps payment hidden while settings load', () => {
    expect(FeatureFlags.payment.key).toBe('payment_enabled')
    expect(FeatureFlags.payment.mode).toBe('opt-in')
    expect(useAppStore().cachedPublicSettings).toBeNull()
    expect(isFeatureFlagEnabled(FeatureFlags.payment)).toBe(false)
  })

  it('only shows payment for a confirmed payment method', () => {
    const store = useAppStore()
    const sidebarFlag = makeSidebarFlag(FeatureFlags.payment)

    store.cachedPublicSettings = { payment_enabled: false } as PublicSettings
    expect(sidebarFlag()).toBe(false)

    store.cachedPublicSettings = { payment_enabled: true } as PublicSettings
    expect(sidebarFlag()).toBe(true)

    store.cachedPublicSettings = {} as PublicSettings
    expect(sidebarFlag()).toBe(false)
  })
})

describe('resolveFeatureFlag', () => {
  beforeEach(() => {
    resetStores()
  })

  it('reads an explicit boolean from the given settings object', () => {
    expect(resolveFeatureFlag({ payment_enabled: false } as PublicSettings, FeatureFlags.payment)).toBe(false)
    expect(resolveFeatureFlag({ payment_enabled: true } as PublicSettings, FeatureFlags.payment)).toBe(true)
    expect(resolveFeatureFlag({ available_channels_enabled: true } as PublicSettings, FeatureFlags.availableChannels)).toBe(true)
  })

  it('falls back to the declared mode when settings are missing or the key is absent', () => {
    expect(resolveFeatureFlag(undefined, FeatureFlags.payment)).toBe(false)
    expect(resolveFeatureFlag(null, FeatureFlags.payment)).toBe(false)
    expect(resolveFeatureFlag({} as PublicSettings, FeatureFlags.payment)).toBe(false)
    expect(resolveFeatureFlag({} as PublicSettings, FeatureFlags.availableChannels)).toBe(false)
  })

  it('backs isFeatureFlagEnabled with the same resolution', () => {
    useAppStore().cachedPublicSettings = { payment_enabled: false } as PublicSettings
    expect(isFeatureFlagEnabled(FeatureFlags.payment)).toBe(false)
  })
})
