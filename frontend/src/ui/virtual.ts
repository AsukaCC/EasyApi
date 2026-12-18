import {
  Virtualizer,
  elementScroll,
  observeElementRect,
  observeElementOffset,
  type VirtualizerOptions,
} from '@tanstack/virtual-core'
import { ref, watch, shallowRef, onMounted, onUnmounted, type Ref } from './state'
export { Virtualizer, observeElementRect }
type Options = VirtualizerOptions<HTMLElement, Element>
export function useVirtualizer(
  settings: Ref<Partial<Options> & Pick<Options, 'count' | 'estimateSize' | 'getScrollElement'>>,
) {
  const version = ref(0)
  const options = () => ({
    observeElementRect,
    observeElementOffset,
    scrollToFn: elementScroll,
    ...settings.value,
    onChange: () => {
      version.value++
    },
  })
  const instance = new Virtualizer<HTMLElement, Element>(options())
  onMounted(() => {
    onUnmounted(instance._didMount())
    watch(
      () => [settings.value, settings.value.getScrollElement()],
      () => {
        instance.setOptions(options())
        instance._willUpdate()
        version.value++
      },
      { immediate: true },
    )
  })
  // The virtualizer keeps the same identity while its visible range changes.
  const state = shallowRef(instance)
  Object.defineProperty(state, 'value', {
    get() {
      void version.value
      return instance
    },
  })
  return state
}
