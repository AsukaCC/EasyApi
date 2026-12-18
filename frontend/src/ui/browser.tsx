import { useRef, useLayoutEffect, type ReactNode } from 'react'
import Sortable from 'sortablejs'
import { ref, onMounted, onUnmounted, watch, type Ref } from './state'

export function useDebounceFn<T extends unknown[]>(fn: (...args: T) => unknown, ms = 0) {
  let timer: number | undefined
  const cancel = () => window.clearTimeout(timer)
  onUnmounted(cancel)
  return Object.assign(
    (...args: T) => {
      cancel()
      timer = window.setTimeout(() => fn(...args), ms)
    },
    { cancel },
  )
}
export function useIntervalFn(
  fn: () => unknown,
  ms: number,
  opts: { immediate?: boolean; immediateCallback?: boolean } = {},
) {
  let timer: number | undefined
  let active = opts.immediate !== false
  let mounted = false
  const pause = () => {
    active = false
    window.clearInterval(timer)
  }
  const resume = () => {
    pause()
    active = true
    if (mounted) {
      if (opts.immediateCallback) fn()
      timer = window.setInterval(fn, ms)
    }
  }
  onMounted(() => {
    mounted = true
    if (active) resume()
  })
  onUnmounted(() => {
    mounted = false
    pause()
  })
  return { pause, resume }
}
export function useEventListener(target: EventTarget, event: string, fn: EventListener) {
  onMounted(() => target.addEventListener(event, fn))
  onUnmounted(() => target.removeEventListener(event, fn))
}
export function useMediaQuery(query: string) {
  const media = window.matchMedia(query)
  const matches = ref(media.matches)
  useEventListener(media, 'change', () => (matches.value = media.matches))
  return matches
}
export function useWindowSize() {
  const width = ref(window.innerWidth),
    height = ref(window.innerHeight)
  useEventListener(window, 'resize', () => {
    width.value = window.innerWidth
    height.value = window.innerHeight
  })
  return { width, height }
}
export function useResizeObserver(target: Ref | Ref[], fn: () => void) {
  onMounted(() => {
    const observer = new ResizeObserver(fn)
    watch(
      Array.isArray(target) ? target : [target],
      (nodes) => {
        observer.disconnect()
        for (const node of nodes) if (node instanceof Element) observer.observe(node)
      },
      { immediate: true },
    )
    onUnmounted(() => observer.disconnect())
  })
}
export function SortableList({
  children,
  modelValue,
  onUpdateModelValue,
  onEnd,
  animation,
  handle,
  ...rest
}: {
  children?: ReactNode
  [k: string]: any
}) {
  const container = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = container.current!
    const sortable = Sortable.create(el, {
      animation,
      handle,
      onEnd(event) {
        const { oldIndex: a, newIndex: b, item } = event
        if (a == null || b == null || a === b) return
        el.removeChild(item)
        el.insertBefore(item, el.children[a] ?? null)
        const next = [...modelValue]
        next.splice(b, 0, next.splice(a, 1)[0])
        onUpdateModelValue(next)
        onEnd?.(event)
      },
    })
    return () => sortable.destroy()
  }, [animation, handle, modelValue, onUpdateModelValue, onEnd])
  return (
    <div ref={container} {...rest}>
      {children}
    </div>
  )
}
