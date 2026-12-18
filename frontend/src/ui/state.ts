import { autorun, computed as derive, configure, observable, reaction, toJS, untracked } from 'mobx'
import { createElement, lazy, type CSSProperties as ReactStyle } from 'react'

configure({ enforceActions: 'never' })
export type CSSProperties = ReactStyle & Record<string, unknown>
export type StyleValue = CSSProperties | string | undefined | false | StyleValue[]
export type Component = any
export type PropType<T> = { new (...args: any[]): T } | Function
const signal = Symbol('cell')
export interface Ref<T = any> {
  readonly [signal]: true
  value: T
}
export type ComputedRef<T> = Ref<T>
export type WatchSource<T = any> = Ref<T> | (() => T)
export function ref<T = any>(): Ref<T | undefined>
export function ref<T>(value: T): Ref<T>
export function ref<T>(value?: T, deep = true): Ref<T | undefined> {
  const box = observable.box(value, { deep })
  return {
    [signal]: true,
    get value() {
      return box.get()
    },
    set value(next) {
      box.set(next)
    },
  }
}
export function shallowRef<T = any>(): Ref<T | undefined>
export function shallowRef<T>(v: T): Ref<T>
export function shallowRef<T>(v?: T) {
  const box = observable.box(v, { deep: false })
  return {
    [signal]: true as const,
    get value() {
      return box.get()
    },
    set value(n) {
      box.set(n)
    },
  }
}
export function reactive<T extends object>(obj: T): T {
  return observable(obj)
}
export const toRaw = toJS
export const markRaw = <T>(v: T) => v
export const readonly = <T>(v: T) => v
export function computed<T>(read: (() => T) | { get: () => T; set: (v: T) => void }): Ref<T> {
  const derived = derive(typeof read === 'function' ? read : read.get)
  return {
    [signal]: true,
    get value() {
      return derived.get()
    },
    set value(n: T) {
      if (typeof read !== 'function') read.set(n)
    },
  }
}
export function toRef<T, K extends keyof T>(obj: T, key: K): Ref<T[K]> {
  return computed({ get: () => obj[key], set: (v) => (obj[key] = v) })
}
export function isRef(v: any): v is Ref {
  return v?.[signal] === true
}
export type Values<T> = { [K in keyof T]: T[K] extends Ref<infer R> ? R : T[K] }
export function bindings<T extends object>(fields: T): Values<T> {
  return new Proxy(fields, {
    get(o, k) {
      const v = Reflect.get(o, k)
      return isRef(v) ? v.value : v
    },
    set(o, k, v) {
      const current = Reflect.get(o, k)
      if (isRef(current)) {
        current.value = v
        return true
      }
      return Reflect.set(o, k, v)
    },
  }) as Values<T>
}
export interface Scope {
  uid: number
  mounted: boolean
  mounts: Array<() => unknown>
  dispose: Array<() => unknown>
  attrs: Record<string, any>
  refs: Record<string, Ref>
}
let current: Scope | undefined
export function scoped<T>(scope: Scope | undefined, fn: () => T) {
  const parent = current
  current = scope
  try {
    return untracked(fn)
  } finally {
    current = parent
  }
}
export function getCurrentInstance() {
  return current
}
export function useId() {
  return 'easy-' + current!.uid
}
export function useAttrs() {
  return current!.attrs
}
export function useTemplateRef<T>(key: string) {
  const field = shallowRef<T | null>(null)
  current!.refs[key] = field
  return field
}
export function onMounted(fn: () => any) {
  if (current) current.mounts.push(fn)
  else queueMicrotask(fn)
}
export function onUnmounted(fn: () => unknown) {
  current?.dispose.push(fn)
}
export const onBeforeUnmount = onUnmounted,
  onScopeDispose = onUnmounted
export function nextTick<T = void>(fn?: () => T) {
  return Promise.resolve()
    .then(() => Promise.resolve())
    .then(fn)
}
type ValueOf<S> = S extends Ref<infer V> ? V : S extends () => infer V ? V : S
type WatchValue<T> = T extends readonly unknown[] ? { [K in keyof T]: ValueOf<T[K]> } : ValueOf<T>
type Options = { immediate?: boolean; deep?: boolean; flush?: 'post' | 'pre' | 'sync'; once?: boolean }
export function watch<const S>(
  source: S,
  callback: (v: WatchValue<S>, previous: WatchValue<S>, cleanup: (fn: () => void) => void) => unknown,
  options: Options = {},
) {
  const scope = current
  let cleanup: (() => void) | undefined
  const read = (v: any): any => (typeof v === 'function' ? v() : isRef(v) ? v.value : v)
  const deep = options.deep || (typeof source === 'object' && !Array.isArray(source) && !isRef(source))
  const getter = () => {
    const v = Array.isArray(source) ? source.map(read) : read(source)
    if (deep) {
      if (Array.isArray(v)) v.forEach((x) => toJS(x))
      else toJS(v)
    }
    return v
  }
  let stop: (() => void) | undefined
  const create = () => {
    stop = reaction(
      getter,
      (v, old, r) => {
        cleanup?.()
        scoped(scope, () =>
          callback(v, old, (fn) => {
            cleanup = fn
          }),
        )
        if (options.once) r.dispose()
      },
      {
        fireImmediately: options.immediate,
        equals: deep
          ? () => false
          : Array.isArray(source)
            ? (a, b) => a.length === b.length && a.every((x: unknown, i: number) => Object.is(x, b[i]))
            : Object.is,
        scheduler:
          options.flush === 'sync'
            ? undefined
            : options.flush === 'post'
              ? (fn) => setTimeout(fn, 0)
              : queueMicrotask,
      },
    )
  }
  let cancelled = false
  if (scope && !scope.mounted)
    scope.mounts.push(() => {
      if (!cancelled) create()
    })
  else create()
  const dispose = () => {
    cancelled = true
    stop?.()
    cleanup?.()
  }
  onUnmounted(dispose)
  return dispose
}
export function watchEffect(fn: (cleanup: (f: () => void) => void) => void) {
  let cleanup: (() => void) | undefined
  let stop: (() => void) | undefined
  let cancelled = false
  const start = () => {
    if (!cancelled)
      stop = autorun(() => {
        cleanup?.()
        fn((f) => (cleanup = f))
      })
  }
  if (current && !current.mounted) current.mounts.push(start)
  else start()
  const dispose = () => {
    cancelled = true
    stop?.()
    cleanup?.()
  }
  onUnmounted(dispose)
  return dispose
}
const stores = new Map<string, unknown>()
export function resetStores() {
  stores.clear()
}
export function defineStore<T extends object>(name: string, init: () => T) {
  return () => {
    if (!stores.has(name))
      stores.set(
        name,
        scoped(undefined, () => bindings(init())),
      )
    return stores.get(name) as Values<T>
  }
}
export function storeToRefs<T extends object>(store: T) {
  return Object.fromEntries(Object.keys(store).map((key) => [key, toRef(store, key as keyof T)])) as {
    [K in keyof T]: Ref<T[K]>
  }
}
export const defineAsyncComponent = lazy
export function h(type: any, attributes?: any, children?: any): any {
  if (typeof attributes === 'string' || Array.isArray(attributes))
    return createElement(type, null, attributes)
  const props: Record<string, unknown> = {}
  for (const [key, v] of Object.entries(attributes ?? {}))
    props[
      key === 'class'
        ? 'className'
        : key.startsWith('data-') || key.startsWith('aria-')
          ? key
          : key.replace(/-([a-z])/g, (_, s) => s.toUpperCase())
    ] = v
  return createElement(type, props, ...(Array.isArray(children) ? children : [children]))
}
export function defineComponent(spec: {
  name?: string
  inheritAttrs?: boolean
  props?: Record<string, any>
  emits?: string[]
  setup: (
    p: any,
    ctx: { emit: (event: string, ...args: any[]) => void; attrs: Record<string, any> },
  ) => () => any
}) {
  return (props: Record<string, any>) => {
    const defaults = Object.fromEntries(
      Object.entries(spec.props || {}).map(([key, rule]) => [key, rule.default]),
    )
    const emit = (key: string, ...args: any[]) =>
      props['on' + key[0].toUpperCase() + key.slice(1).replace(/[:-](\w)/g, (_, s) => s.toUpperCase())]?.(
        ...args,
      )
    return spec.setup({ ...defaults, ...props }, { emit, attrs: props })()
  }
}
