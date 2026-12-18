import { beforeEach, expect, it, vi } from 'vitest'

const { get, put } = vi.hoisted(() => ({ get: vi.fn(), put: vi.fn() }))
vi.mock('@/api/client', () => ({ apiClient: { get, put } }))
import { getAll, getAllIncludingInactive, invalidateGroupListCache, updateSortOrder } from '@/api/admin/groups'

beforeEach(() => {
  invalidateGroupListCache()
  vi.resetAllMocks()
  get.mockResolvedValue({ data: ['old'] })
})

it('refreshes both cached lists only after a successful reorder', async () => {
  const lists = () => Promise.all([getAll(), getAllIncludingInactive()])
  const updates = [{ id: 'fixture', sort_order: 10 }]
  expect(await lists()).toEqual([['old'], ['old']])
  get.mockResolvedValue({ data: ['new'] })
  put.mockRejectedValueOnce(new Error('group not found'))
  await expect(updateSortOrder(updates)).rejects.toThrow('group not found')
  expect(await lists()).toEqual([['old'], ['old']])
  put.mockResolvedValueOnce({ data: { message: 'Sort order updated successfully' } })
  await updateSortOrder(updates)
  expect(put).toHaveBeenLastCalledWith('/admin/groups/sort-order', { updates })
  expect(await lists()).toEqual([['new'], ['new']])
})
