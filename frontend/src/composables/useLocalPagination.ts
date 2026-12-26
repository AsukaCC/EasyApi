import { computed, ref } from '@/ui/state'
import { getPageSizePreferences } from './usePersistedPageSize'

/** For endpoints that return the complete collection. Filter before paging. */
export function useLocalPagination<T>(source: () => T[]) {
  const preferences = getPageSizePreferences(1000)
  const requestedPage = ref(1)
  const pageSize = ref(preferences.pageSize)
  const total = computed(() => source().length)
  const page = computed(() => Math.min(requestedPage.value, Math.max(1, Math.ceil(total.value / pageSize.value))))
  const rows = computed(() => {
    const offset = (page.value - 1) * pageSize.value
    return source().slice(offset, offset + pageSize.value)
  })
  const reset = () => { requestedPage.value = 1 }
  const updatePage = (next: number) => { requestedPage.value = next }
  const updateSize = (size: number) => { pageSize.value = size; reset() }
  return { rows, total, page, pageSize, reset, updatePage, updateSize }
}
