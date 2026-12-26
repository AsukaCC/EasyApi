import type { BasePaginationResponse } from '@/types'

/** Collect only the fields needed for a selector, in the server's stable page order. */
export async function collectPageOptions<T extends { id: string }, R>(
  fetch: (page: number) => Promise<BasePaginationResponse<T>>,
  project: (item: T) => R | undefined,
  current: () => boolean,
): Promise<R[] | null> {
  const choices = new Map<string, R>()
  let seen = 0
  for (let page = 1; ; page++) {
    const response = await fetch(page)
    if (!current()) return null
    const items = response.items ?? []
    for (const item of items) {
      const option = project(item)
      if (option !== undefined) choices.set(item.id, option)
    }
    seen += items.length
    if (!items.length || seen >= response.total || !(page < response.pages)) break
  }
  return [...choices.values()]
}

export function collectKeyOptions(list: typeof import('@/api/keys').list, current: () => boolean) {
  return collectPageOptions(
    page => list(page, 200, { sort_by: 'name', sort_order: 'asc' }),
    ({ id, name }) => ({ id, name }),
    current,
  )
}
