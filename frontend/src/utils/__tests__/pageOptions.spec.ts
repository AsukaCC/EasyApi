import { expect, it, vi } from 'vitest'
import { collectPageOptions } from '../pageOptions'

function fetchPage(page: number) {
  return Promise.resolve({
    page, page_size: 2, pages: 3, total: 5,
    items: (page === 1 ? ['a', 'b'] : page === 2 ? ['b', 'c'] : ['d']).map(id => ({ id, active: id !== 'a' })),
  })
}

it('reads every page even when the first one has no eligible options, deduplicating moved rows', async () => {
  const fetch = vi.fn(fetchPage)
  const options = await collectPageOptions(fetch, item => item.id > 'b' ? item.id : undefined, () => true)
  expect(fetch.mock.calls).toEqual([[1], [2], [3]])
  expect(options).toEqual(['c', 'd'])
})

it('stops fetching when the selector is closed', async () => {
  const fetch = vi.fn(fetchPage)
  expect(await collectPageOptions(fetch, item => item.id, () => false)).toBeNull()
  expect(fetch).toHaveBeenCalledTimes(1)
})
