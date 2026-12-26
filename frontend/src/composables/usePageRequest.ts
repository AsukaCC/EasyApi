import { onBeforeUnmount } from '@/ui/state'

type Page = {
  page: number
  page_size: number
  total: number
  items: unknown[]
  pages?: number
}

// A deletion or cleanup can remove the page that the user just requested.
// Keep this to one retry, with the same filters, sort order and cancellation token.
export async function readListPage<T extends Page>(
  page: number,
  request: (page: number) => Promise<T>,
  isCurrent: () => boolean,
): Promise<T> {
  const result = await request(page)
  if (page <= 1 || result.items?.length || !isCurrent()) return result
  const last = Math.max(1, result.page_size > 0 ? Math.ceil(result.total / result.page_size) : result.pages ?? 1)
  return page > last ? request(last) : result
}

/** Ignore late responses even for clients that do not implement transport cancellation. */
export function usePageRequest(loading: { value: boolean }) {
  let generation = 0
  const cancel = () => { generation++; loading.value = false }
  onBeforeUnmount(cancel)

  async function load<T extends Page>(
    page: number,
    request: (page: number) => Promise<T>,
    apply: (data: T) => void,
    fail: (error: unknown) => void,
  ) {
    const id = ++generation
    loading.value = true
    try {
      const data = await readListPage(page, request, () => id === generation)
      if (id === generation) apply(data)
    } catch (error) {
      if (id === generation) fail(error)
    } finally {
      if (id === generation) loading.value = false
    }
  }

  return { load, cancel }
}
