import { render } from '@testing-library/react'
import { createElement } from 'react'
import { view } from '@/ui/view'
import { ref } from '@/ui/state'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useInitialLoading, usePageLoading } from '../usePageLoading'
import { _resetNavigationLoadingInstance, useNavigationLoadingState } from '../useNavigationLoading'

beforeEach(() => { vi.useFakeTimers(); _resetNavigationLoadingInstance() })
afterEach(() => { _resetNavigationLoadingInstance(); vi.useRealTimers() })

describe('page loading lifecycle', () => {
  it('preserves a settled result even if it was empty when reloading', () => {
    const pending = ref(true)
    let initial: ReturnType<typeof useInitialLoading> | undefined
    const Region = view('Region', [], [], [], () => {
      initial = useInitialLoading(() => pending.value)
      return () => null
    })
    const scope = render(createElement(Region))
    expect(initial?.value).toBe(true)
    pending.value = false
    expect(initial?.value).toBe(false)
    pending.value = true
    expect(initial?.value).toBe(false)
    scope.unmount()
  })

  it('releases pending loads on scope disposal and tracks subsequent reloads', () => {
    const loading = ref(true)
    const state = useNavigationLoadingState()
    const Loading=view('Loading',[],[],[],()=>{usePageLoading(loading);return ()=>null})
    const scope=render(createElement(Loading))
    vi.advanceTimersByTime(state.ANTI_FLICKER_DELAY)
    expect(state.isLoading.value).toBe(true)
    loading.value = false
    expect(state.isLoading.value).toBe(false)
    loading.value = true
    vi.advanceTimersByTime(state.ANTI_FLICKER_DELAY)
    expect(state.isLoading.value).toBe(true)
    scope.unmount()
    expect(state.isLoading.value).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
  })
})
