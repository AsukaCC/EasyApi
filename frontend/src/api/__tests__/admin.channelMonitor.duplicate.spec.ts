import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { post } = vi.hoisted(() => ({
  post: vi.fn(),
}))

vi.mock('@/api/client', () => ({
  apiClient: { post },
}))

let duplicate: typeof import('@/api/admin/channelMonitor').duplicate

const adminId = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const otherAdminId = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const sourceId = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc'
const copyId = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd'
const firstNonce = '11111111-1111-4111-8111-111111111111'
const secondNonce = '22222222-2222-4222-8222-222222222222'

describe('admin channel monitor duplicate API', () => {
  beforeEach(async () => {
    vi.resetModules()
    ;({ duplicate } = await import('@/api/admin/channelMonitor'))
    localStorage.clear()
    sessionStorage.clear()
    localStorage.setItem('auth_user', JSON.stringify({ id: adminId }))
    post.mockReset()
    post.mockResolvedValue({ data: { id: copyId, name: 'primary (Copy)' } })
    vi.spyOn(globalThis.crypto, 'randomUUID').mockReturnValue(secondNonce).mockReturnValueOnce(firstNonce)
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('sends a stable idempotency key with the duplicate request', async () => {
    const monitor = await duplicate(sourceId)

    expect(post).toHaveBeenCalledWith(`/admin/channel-monitors/${sourceId}/duplicate`, undefined, {
      headers: {
        'Idempotency-Key': `channel-monitor-duplicate-${firstNonce}`,
      },
    })
    expect(monitor).toEqual({ id: copyId, name: 'primary (Copy)' })
    expect(sessionStorage.length).toBe(0)
  })

  it('replaces an oversized legacy key before retrying', async () => {
    const stored = `easysub2api:admin:channel-monitor-duplicate:${adminId}:${sourceId}`
    const legacyKey = `channel-monitor-duplicate-${adminId}-${sourceId}-${secondNonce}`
    expect(legacyKey.length).toBeGreaterThan(128)
    sessionStorage.setItem(stored, legacyKey)
    await duplicate(sourceId)
    expect(post.mock.calls[0][2].headers['Idempotency-Key']).toBe(`channel-monitor-duplicate-${firstNonce}`)
    expect(sessionStorage.getItem(stored)).toBeNull()
  })

  it('reuses the operation key after an ambiguous failed request', async () => {
    post.mockRejectedValueOnce(new Error('network timeout'))
    await expect(duplicate(sourceId)).rejects.toThrow('network timeout')

    post.mockResolvedValueOnce({ data: { id: copyId, name: 'retry (Copy)' } })
    await duplicate(sourceId)

    expect(post).toHaveBeenCalledTimes(2)
    expect(post.mock.calls[1][2].headers).toEqual(post.mock.calls[0][2].headers)
    expect(sessionStorage.length).toBe(0)
  })

  it('reuses the operation key after a page reload', async () => {
    post.mockRejectedValueOnce(new Error('network timeout'))
    await expect(duplicate(sourceId)).rejects.toThrow('network timeout')
    const firstHeaders = post.mock.calls[0][2].headers

    vi.resetModules()
    post.mockResolvedValueOnce({ data: { id: copyId, name: 'reload (Copy)' } })
    const { duplicate: duplicateAfterReload } = await import('@/api/admin/channelMonitor')
    await duplicateAfterReload(sourceId)

    expect(post).toHaveBeenCalledTimes(2)
    expect(post.mock.calls[1][2].headers).toEqual(firstHeaders)
    expect(sessionStorage.length).toBe(0)
  })

  it('does not reuse an operation key across administrators for the same monitor', async () => {
    post.mockRejectedValueOnce(new Error('first admin timeout'))
    await expect(duplicate(sourceId)).rejects.toThrow('first admin timeout')
    const firstAdminHeaders = post.mock.calls[0][2].headers

    localStorage.setItem('auth_user', JSON.stringify({ id: otherAdminId }))
    post.mockResolvedValueOnce({ data: { id: copyId, name: 'second admin copy' } })
    await duplicate(sourceId)

    expect(post.mock.calls[1][2].headers).not.toEqual(firstAdminHeaders)
    expect(post.mock.calls[1][2].headers).toEqual({
      'Idempotency-Key': `channel-monitor-duplicate-${secondNonce}`,
    })
    expect(sessionStorage.getItem(`easysub2api:admin:channel-monitor-duplicate:${adminId}:${sourceId}`)).toBe(
      firstAdminHeaders['Idempotency-Key']
    )
    expect(sessionStorage.getItem(`easysub2api:admin:channel-monitor-duplicate:${otherAdminId}:${sourceId}`)).toBeNull()
  })

  it('does not persist or reuse keys when the current user cannot be parsed', async () => {
    localStorage.setItem('auth_user', '{invalid json')
    post.mockRejectedValueOnce(new Error('network timeout'))
    await expect(duplicate(sourceId)).rejects.toThrow('network timeout')
    const firstHeaders = post.mock.calls[0][2].headers

    post.mockResolvedValueOnce({ data: { id: copyId, name: 'fallback copy' } })
    await duplicate(sourceId)

    expect(post.mock.calls[1][2].headers).not.toEqual(firstHeaders)
    expect(sessionStorage.length).toBe(0)
  })
})
