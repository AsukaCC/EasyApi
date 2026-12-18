import { render } from '@testing-library/react'
import { createElement } from 'react'
import { view } from '@/ui/view'
import { ref } from '@/ui/state'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { usePageLoading } from '../usePageLoading'
import { _resetNavigationLoadingInstance, useNavigationLoadingState } from '../useNavigationLoading'

beforeEach(() => { vi.useFakeTimers(); _resetNavigationLoadingInstance() })
afterEach(() => { _resetNavigationLoadingInstance(); vi.useRealTimers() })

describe('page loading lifecycle', () => {
  it('releases pending loads on scope disposal and tracks subsequent reloads', () => {
    const loading = ref(true)
    const state = useNavigationLoadingState()
    const Loading=view('Loading',[],[],[],()=>{usePageLoading(loading);return ()=>null})
    const scope=render(createElement(Loading))
    vi.advanceTimersByTime(100)
    expect(state.isLoading.value).toBe(true)
    loading.value = false
    expect(state.isLoading.value).toBe(false)
    loading.value = true
    vi.advanceTimersByTime(100)
    expect(state.isLoading.value).toBe(true)
    scope.unmount()
    expect(state.isLoading.value).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
  })
})
