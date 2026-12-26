import ColumnPicker from '@/components/common/ColumnPicker'
import { computed, reactive } from '@/ui/state'

type ListColumn = { key: string; label: string }

/** Keep the identifying column and row controls available, including after a schema change. */
export function useListColumns<T extends ListColumn>(scope: string, source: () => T[], fixed: string[] = []) {
  const storageKey = 'list-hidden-columns:' + scope
  const hidden = reactive(new Set<string>())
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(storageKey) ?? '[]')
    if (Array.isArray(saved)) {
      for (const key of saved) if (typeof key === 'string') hidden.add(key)
    }
  } catch {
    // Private browsing and invalid preferences both fall back to all columns.
  }

  const choices = computed(() => {
    const columns = source()
    const first = columns.find(col => col.key !== 'select' && col.key !== 'actions')?.key
    return columns.filter(({ key }) => key !== 'actions' && key !== 'select' && key !== first && !fixed.includes(key))
  })
  const canToggle = (key: string) => choices.value.some(column => column.key === key)
  const isVisible = (key: string) => !hidden.has(key) || !canToggle(key)
  const columns = computed(() => source().filter(({ key }) => isVisible(key)))
  const toggle = (key: string) => {
    if (!canToggle(key)) return
    if (hidden.has(key)) hidden.delete(key)
    else hidden.add(key)
    try {
      localStorage.setItem(storageKey, JSON.stringify([...hidden]))
    } catch {
      // Visibility still works for the current visit.
    }
  }
  const picker = () => <ColumnPicker columns={choices.value} isVisible={isVisible} onToggle={toggle} />
  return { columns, picker, isVisible }
}
