import { computed, onScopeDispose, ref, watch, type WatchSource } from '@/ui/state'
import { useNavigationLoadingState } from './useNavigationLoading'

// Each visible loading region owns its progress contribution until it finishes or unmounts.
export function usePageLoading(source: WatchSource<boolean>) {
  const state = useNavigationLoadingState()
  let finish: (() => void) | undefined
  watch(source, (loading) => {
    if (loading && !finish) finish = state.beginPageLoad()
    if (!loading) {
      finish?.()
      finish = undefined
    }
  }, { immediate: true, flush: 'sync' })
  onScopeDispose(() => finish?.())
}

// A completed empty result is still a result. Keep it (or the previous rows/chart)
// mounted during subsequent requests. The surrounding region owns its progress indicator.
export function useInitialLoading(pending: () => boolean | undefined) {
  const settled = ref(false)
  watch(pending, loading => {
    if (!loading) settled.value = true
  }, { immediate: true, flush: 'sync' })
  return computed(() => !settled.value && Boolean(pending()))
}
