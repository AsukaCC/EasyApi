import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { resetStores } from '@/ui/state'
import { useAdminSettingsStore } from '../adminSettings'

const mocks = vi.hoisted(() => ({ getSettings: vi.fn() }))
vi.mock('@/api/admin/settings', () => ({ settingsAPI: { getSettings: mocks.getSettings } }))
beforeEach(() => {
  vi.clearAllMocks()
  localStorage.clear()
  resetStores()
  mocks.getSettings.mockResolvedValue({ ops_monitoring_enabled: true, payment_enabled: true, custom_menu_items: [{ id: 'custom', title: 'Custom' }] })
  vi.spyOn(console, 'error').mockImplementation(() => {})
})
afterEach(() => { vi.restoreAllMocks(); localStorage.clear() })

describe('admin settings fetch retry', () => {
  it('retries the availability snapshot after an initial failure', async () => {
    mocks.getSettings.mockRejectedValueOnce(new Error('Temporarily unavailable'))
    const store = useAdminSettingsStore()
    await store.fetch()
    expect(store.loaded).toBe(false)
    expect(store.loading).toBe(false)
    await store.fetch()
    expect(mocks.getSettings).toHaveBeenCalledTimes(2)
    expect(store.loaded).toBe(true)
    expect(store.paymentEnabled).toBe(true)
    expect(store.customMenuItems).toEqual([{ id: 'custom', title: 'Custom' }])
  })

  it('does not re-publish cached services without a confirmed configuration', async () => {
    localStorage.setItem('payment_enabled_cached', 'true')
    localStorage.setItem('affiliate_enabled_admin_cached', 'true')
    mocks.getSettings.mockRejectedValueOnce(new Error('Offline'))
    const store = useAdminSettingsStore()
    await store.fetch()
    expect(store.paymentEnabled).toBe(false)
    expect(store.affiliateEnabled).toBe(false)
  })

  it('updates availability in both directions and keeps valid data during a transient failure', async () => {
    const store = useAdminSettingsStore()
    await store.fetch()
    expect(store.paymentEnabled).toBe(true)
    mocks.getSettings.mockRejectedValueOnce(new Error('Offline'))
    await store.fetch(true)
    expect(store.paymentEnabled).toBe(true)
    mocks.getSettings.mockResolvedValueOnce({ payment_enabled: false, affiliate_enabled: true })
    await store.fetch(true)
    expect(store.paymentEnabled).toBe(false)
    expect(store.affiliateEnabled).toBe(true)
  })

  it('shares one in-flight fetch across callers', async () => {
    let resolveSettings: (value: unknown) => void = () => undefined
    mocks.getSettings.mockReturnValue(new Promise((resolve) => {
      resolveSettings = resolve
    }))
    const store = useAdminSettingsStore()
    let secondFinished = false
    const first = store.fetch()
    const second = store.fetch().then(() => {
      secondFinished = true
    })
    await Promise.resolve()
    expect(secondFinished).toBe(false)
    expect(mocks.getSettings).toHaveBeenCalledTimes(1)
    resolveSettings({ ops_monitoring_enabled: true, custom_menu_items: [] })
    await Promise.all([first, second])
    expect(store.loaded).toBe(true)
  })

  it('still reuses successfully loaded settings', async () => {
    const store = useAdminSettingsStore()
    await store.fetch()
    await store.fetch()
    expect(mocks.getSettings).toHaveBeenCalledTimes(1)
  })
})
