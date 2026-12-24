import { describe, it, expect, vi } from 'vitest'
import { getFingerprintModels, setFingerprintSchedule, startModelFingerprint } from '../admin/modelFingerprint'

const transport = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), put: vi.fn() }))
vi.mock('@/api/client', () => ({ default: transport }))

describe('administrator diagnostics', () => {
  it('selects the target directly and never sends a personal key or actor for tests', async () => {
    const base = '/admin/accounts/target/model-fingerprint'
    const model = 'gpt-6.2-sol'
    const options = { protocol: 'chat' as const, reasoning_effort: 'low' }
    const signal = new AbortController().signal
    transport.get.mockResolvedValueOnce({ data: [{ id: model }] })
    expect(await getFingerprintModels('target', signal)).toEqual([{ id: model }])
    expect(transport.get).toHaveBeenCalledTimes(1)
    expect(transport.get).toHaveBeenCalledWith(base + '/models', { signal })
    transport.post.mockResolvedValueOnce({ data: { system_test: true } })
    expect(await startModelFingerprint('target', model, options)).toMatchObject({ system_test: true })
    expect(transport.post).toHaveBeenCalledTimes(1)
    expect(transport.post).toHaveBeenCalledWith(base, { model_id: model, ...options })
    transport.put.mockResolvedValueOnce({ data: {} })
    const schedule = { enabled: true, options: { ...options, model_id: model } }
    await setFingerprintSchedule('target', schedule)
    expect(transport.put).toHaveBeenCalledTimes(1)
    expect(transport.put).toHaveBeenCalledWith(base + '/schedule', schedule)
  })
})
