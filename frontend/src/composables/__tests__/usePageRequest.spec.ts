import { describe, expect, it, vi } from 'vitest'
import { usePageRequest } from '../usePageRequest'

vi.mock('@/ui/state', () => ({ onBeforeUnmount: vi.fn() }))

const response = (page: number, items: number[]) => ({ page, items, total: 12, page_size: 10 })

describe('remote pagination', () => {
  it('retries the last existing page once if the last row was removed', async () => {
    const loading = { value: false }
    const request = usePageRequest(loading)
    const fetch = vi.fn(async (page: number) => response(page, page === 2 ? [11, 12] : []))
    const apply = vi.fn()
    await request.load(3, fetch, apply, vi.fn())
    expect(fetch.mock.calls).toEqual([[3], [2]])
    expect(apply).toHaveBeenCalledTimes(1)
    expect(apply).toHaveBeenCalledWith(response(2, [11, 12]))
    expect(loading.value).toBe(false)
  })

  it('ignores late successes, failures, and empty page retries after a query change', async () => {
    const loading = { value: false }
    const request = usePageRequest(loading)
    const apply = vi.fn()
    const fail = vi.fn()
    const fetch = vi.fn(async (page: number) => response(page, []))
    const pending = [
      request.load(3, fetch, apply, fail),
      request.load(1, async () => { throw new Error('stale') }, apply, fail),
      request.load(1, async () => response(1, [1]), apply, fail),
    ]
    expect(loading.value).toBe(true)
    await Promise.all(pending)
    expect(apply).toHaveBeenCalledTimes(1)
    expect(apply).toHaveBeenCalledWith(response(1, [1]))
    expect(fetch).toHaveBeenCalledTimes(1)
    expect(fail).not.toHaveBeenCalled()
    expect(loading.value).toBe(false)
  })

  it('reports only the latest failure and can subsequently retry', async () => {
    const loading = { value: false }
    const request = usePageRequest(loading)
    const apply = vi.fn()
    const fail = vi.fn()
    const canceled = request.load(1, async () => response(1, [7]), apply, fail)
    request.cancel()
    await canceled
    expect(loading.value).toBe(false)
    expect(apply).not.toHaveBeenCalled()
    await request.load(1, async () => { throw new Error('offline') }, apply, fail)
    expect(fail).toHaveBeenCalledTimes(1)
    expect(loading.value).toBe(false)
    await request.load(1, async () => response(1, [9]), apply, fail)
    expect(apply).toHaveBeenCalledTimes(1)
    expect(apply).toHaveBeenCalledWith(response(1, [9]))
  })
})
