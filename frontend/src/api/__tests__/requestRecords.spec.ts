import { beforeEach, describe, expect, it, vi } from 'vitest'
import { list } from '../admin/usage'

const get = vi.hoisted(() => vi.fn())
vi.mock('@/api/client', () => ({ apiClient: { get } }))

describe('admin request ID lookup', () => {
  const id = '00000000-0000-4000-8000-000000000123'
  const params = { scope: 'admin' as const, user_id: 'member', request_id: id, page_size: 20 }
  const options = { basePath: '/admin/accounts/admin-usage', signal: new AbortController().signal }
  const missing = { data: { total: 0, items: [] } }

  beforeEach(() => { get.mockReset() })

  it('prefers an exact archive ID and never retries permission errors', async () => {
    get.mockResolvedValueOnce({ data: { total: 1, items: [{ request_id: id }] } })
    expect((await list(params, options)).total).toBe(1)
    get.mockRejectedValueOnce({ status: 403 })
    await expect(list(params, options)).rejects.toMatchObject({ status: 403 })
    expect(get).toHaveBeenCalledTimes(2)
  })

  it('also accepts the server UUID with the same scope and filters', async () => {
    get.mockResolvedValueOnce(missing).mockResolvedValueOnce({ data: { total: 1, items: [{ request_id: 'client:' + id }] } })
    expect((await list(params, options)).items[0].request_id).toBe('client:' + id)
    expect(get).toHaveBeenLastCalledWith(options.basePath, {
      params: { ...params, request_id: 'client:' + id }, signal: options.signal,
    })
  })

  it('never repeats a prefixed, unfiltered or cancelled request', async () => {
    get.mockResolvedValue(missing)
    await list({ request_id: 'client:' + id })
    await list({ scope: 'regular' })
    const controller = new AbortController()
    controller.abort()
    await list(params, { signal: controller.signal })
    expect(get).toHaveBeenCalledTimes(3)
  })
})
