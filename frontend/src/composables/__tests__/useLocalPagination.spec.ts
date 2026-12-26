import { afterEach, expect, it } from 'vitest'
import { ref } from '@/ui/state'
import { useLocalPagination } from '../useLocalPagination'

afterEach(() => { localStorage.clear() })

it('filters before paginating, clamps a shrinking list and resets after resizing', () => {
  const list = ref(Array.from({ length: 47 }, (_, i) => i + 1))
  const search = ref('')
  const view = useLocalPagination(() => list.value.filter(n => String(n).includes(search.value)))
  view.updateSize(20)
  view.updatePage(3)
  expect(view.rows.value).toEqual([41, 42, 43, 44, 45, 46, 47])
  search.value = '3'
  expect(view.total.value).toBe(14)
  expect(view.page.value).toBe(1)
  expect(view.rows.value).toContain(43)
  search.value = ''
  view.updateSize(10)
  expect(view.page.value).toBe(1)
  expect(view.rows.value).toHaveLength(10)
  list.value = []
  expect(view.page.value).toBe(1)
  expect(view.rows.value).toEqual([])
})
