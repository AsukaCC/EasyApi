import { afterEach, describe, expect, it } from 'vitest'

import { getPageSizePreferences, getPersistedPageSize } from '@/composables/usePersistedPageSize'

describe('usePersistedPageSize', () => {
  afterEach(() => {
    localStorage.clear()
    delete window.__APP_CONFIG__
  })

  it('caps and deduplicates presets for endpoints with lower page limits', () => {
    window.__APP_CONFIG__ = {
      table_default_page_size: 1000,
      table_page_size_options: [10, 20, 200, 500, 1000]
    } as any
    expect(getPageSizePreferences(100)).toEqual({ pageSize: 100, pageSizes: [10, 20, 100] })
    expect(getPageSizePreferences(200)).toEqual({ pageSize: 200, pageSizes: [10, 20, 200] })
    expect(getPersistedPageSize()).toBe(1000)
  })

  it('uses the system table default instead of stale localStorage state', () => {
    window.__APP_CONFIG__ = {
      table_default_page_size: 1000,
      table_page_size_options: [20, 50, 1000]
    } as any
    localStorage.setItem('table-page-size', '50')
    localStorage.setItem('table-page-size-source', 'user')

    expect(getPersistedPageSize()).toBe(1000)
  })
})
