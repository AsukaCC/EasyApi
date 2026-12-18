import {
  useRef,
  cloneElement,
  createElement,
  isValidElement,
  useLayoutEffect,
  useState,
  useImperativeHandle,
  Fragment,
  type ReactNode,
  type Ref as ReactRef,
} from 'react'
import { createPortal } from 'react-dom'
import { observer } from 'mobx-react-lite'
import { observable, runInAction } from 'mobx'
import { bindings, scoped, computed, type Scope, type Ref } from './state'
export { bindings, Fragment }
export { translate } from '@/i18n'

type Fields = Record<string, any>
type Render = () => ReactNode
let nextId = 0
function eventName(name: string) {
  return 'on' + name[0].toUpperCase() + name.slice(1).replace(/[:-](\w)/g, (_, s) => s.toUpperCase())
}
class Controller implements Scope {
  mounted = false
  uid = ++nextId
  mounts: Scope['mounts'] = []
  dispose: Scope['dispose'] = []
  refs: Scope['refs'] = {}
  exposed: Fields = {}
  inherit = true
  fallback: Fields = {}
  private revisions = observable.map<string, number>()
  private callbacks = new Map<string, (node: any) => void>()
  private data: Fields = {}
  private changes = new Set<string>()
  props = new Proxy({} as Fields, {
    get: (_, key: string) => {
      this.revisions.get(key)
      const value = this.data[key]
      return value === undefined ? this.fallback[key] : value
    },
    ownKeys: () => Reflect.ownKeys({ ...this.fallback, ...this.data }),
    getOwnPropertyDescriptor: () => ({ enumerable: true, configurable: true }),
  })
  // Keep one props object for business controllers. Changes are published to
  // MobX after commit, so a render never notifies sibling components.
  attrs: Fields = {}
  get slots() {
    return this.data.slots ?? {}
  }
  constructor(
    private keys: string[],
    private listeners: string[],
    flags: string[],
    input: Fields,
  ) {
    flags.forEach((k) => (this.fallback[k] = false))
    this.update(input)
    this.changes.clear()
  }
  update(input: Fields) {
    for (const k of new Set([...Object.keys(this.data), ...Object.keys(input)]))
      if (!Object.is(this.data[k], input[k])) this.changes.add(k)
    this.data = input
    for (const k of Object.keys(this.attrs)) delete this.attrs[k]
    for (const [k, v] of Object.entries(input))
      if (!this.keys.includes(k) && !this.listeners.includes(k) && !['children', 'slots', 'ref'].includes(k))
        this.attrs[k] = v
  }
  commit() {
    for (const k of this.changes) this.revisions.set(k, (this.revisions.get(k) ?? 0) + 1)
    this.changes.clear()
  }
  inputs<T = Fields>(): T {
    return this.props as T
  }
  defaults<T>(values: Fields): Required<T> {
    for (const [k, v] of Object.entries(values))
      this.fallback[k] = typeof v === 'function' && v.length === 0 ? v() : v
    return this.props as Required<T>
  }
  model<T>(name: string, opts: Fields): Ref<T> {
    if ('default' in opts) this.defaults({ [name]: opts.default })
    return computed({ get: () => this.props[name], set: (v) => this.emit('update:' + name, v) })
  }
  emit = (key: string, ...args: any[]) => this.data[eventName(key)]?.(...args)
  events<T>() {
    return this.emit as T extends (...args: any[]) => unknown ? T : typeof this.emit
  }
  expose<T extends Fields>(fields: T) {
    const handle = bindings(fields)
    this.exposed = handle
    return handle
  }
  attach(name: string, cell?: any) {
    if (!this.callbacks.has(name))
      this.callbacks.set(name, (node) => {
        const ref = cell ?? this.refs[name]
        if (ref) ref.value = node
      })
    return this.callbacks.get(name)
  }
  slot(name: string, args: Fields, fallback?: Render) {
    const slot = this.slots[name]
    return slot
      ? slot(args)
      : name === 'default' && this.data.children != null
        ? this.data.children
        : fallback?.()
  }
}
export function view<H = Fields>(
  name: string,
  keys: string[],
  events: string[],
  flags: string[],
  setup: (context: Controller) => Render & { handle?: H },
) {
  // React owns rendering and teardown. The controller keeps per-mount form
  // state, timers and subscriptions separate from the shared account stores.
  const View = observer(function Screen(input: Fields) {
    const [{ scope, render }] = useState(() => {
      const scope = new Controller(keys, events, flags, input)
      return { scope, render: scoped(scope, () => setup(scope)) }
    })
    scope.update(input)
    useImperativeHandle(input.ref as ReactRef<Fields>, () => scope.exposed, [scope])
    useLayoutEffect(() => runInAction(() => scope.commit()))
    useLayoutEffect(() => {
      scope.mounted = true
      for (const fn of scope.mounts) scoped(scope, fn)
      return () => {
        scope.mounted = false
        for (const fn of scope.dispose.splice(0)) fn()
      }
    }, [scope])
    const node = render()
    if (
      !scope.inherit ||
      !isValidElement<Fields>(node) ||
      node.type === Fragment ||
      !Object.keys(scope.attrs).length
    )
      return node
    const merge = typeof node.type === 'string' ? dom : props
    return cloneElement(node, merge(node.props, scope.attrs))
  })
  View.displayName = name
  return View as React.FunctionComponent<Fields & { ref?: ReactRef<H> }>
}
function classes(v: any): string {
  if (!v) return ''
  if (Array.isArray(v)) return v.map(classes).filter(Boolean).join(' ')
  if (typeof v === 'object')
    return Object.keys(v)
      .filter((k) => v[k])
      .join(' ')
  return String(v)
}
function style(v: any): Fields {
  if (Array.isArray(v)) return Object.assign({}, ...v.map(style))
  if (typeof v === 'string')
    return Object.fromEntries(
      v
        .split(';')
        .filter((p) => p.includes(':'))
        .map((p) => [p.slice(0, p.indexOf(':')).trim(), p.slice(p.indexOf(':') + 1).trim()])
        .map(([k, v]) => [k.startsWith('--') ? k : k.replace(/-(\w)/g, (_, s) => s.toUpperCase()), v]),
    )
  return v || {}
}
export function chain(...handlers: any[]) {
  return (...args: any[]) => {
    for (const fn of handlers) if (typeof fn === 'function') fn(...args)
  }
}
export function props(...sources: Fields[]): any {
  const result: Fields = {}
  for (const source of sources)
    for (const [k, v] of Object.entries(source || {})) {
      if (k === 'className' || k === 'class') result.className = classes([result.className, v])
      else if (k === 'style') result.style = { ...result.style, ...style(v) }
      else if (/^on[A-Z]/.test(k) && result[k] && v) result[k] = chain(result[k], v)
      else result[k] = v
    }
  return result
}
export function dom(...sources: Fields[]): any {
  const data = props(...sources)
  if (data.onNativeChange) {
    const { onNativeChange, ref } = data
    delete data.onNativeChange
    data.ref = (el: HTMLElement | null) => {
      ref?.(el)
      if (!el) return
      el.addEventListener('change', onNativeChange)
      return () => {
        el.removeEventListener('change', onNativeChange)
        ref?.(null)
      }
    }
  }
  if (data.value != null && !data.onChange && data.onInput) data.onChange = () => {}
  return data
}
export function event(mods: string[], fn: any) {
  return (e: any, ...args: any[]) => {
    if (mods.includes('self') && e.currentTarget !== e.target) return
    const keys: Fields = {
      enter: 'Enter',
      esc: 'Escape',
      space: ' ',
      tab: 'Tab',
      up: 'ArrowUp',
      down: 'ArrowDown',
      left: 'ArrowLeft',
      right: 'ArrowRight',
      delete: 'Delete',
    }
    if (mods.some((m) => keys[m] && keys[m] !== e.key)) return
    if (mods.includes('stop')) e.stopPropagation()
    if (mods.includes('prevent')) e.preventDefault()
    return fn?.(e, ...args)
  }
}
export function control(
  tag: string,
  type: string,
  value: any,
  set: (next: any) => void,
  mods: string[],
  option: any,
) {
  const convert = (v: any) => {
    if (mods.includes('trim') && typeof v === 'string') v = v.trim()
    if (type === 'number' || mods.includes('number')) {
      const n = parseFloat(v)
      if (!Number.isNaN(n)) return n
    }
    return v
  }
  if (type === 'checkbox') {
    const list = Array.isArray(value)
    return {
      checked: list ? value.includes(option) : !!value,
      onChange: (e: any) =>
        set(
          !list
            ? e.target.checked
            : e.target.checked
              ? [...value, option]
              : value.filter((x: any) => x !== option),
        ),
    }
  }
  if (type === 'radio') return { checked: value === option, onChange: () => set(option) }
  return {
    value: value ?? '',
    onChange: (e: any) => {
      const el = e.currentTarget
      if (tag === 'select' && el.multiple) set(Array.from(el.selectedOptions, (o: any) => convert(o.value)))
      else set(convert(el.value))
    },
  }
}
type Item<T> = T extends readonly (infer V)[]
  ? V
  : T extends number
    ? number
    : T extends Iterable<infer V>
      ? V
      : T extends object
        ? T[keyof T]
        : never
export function list<T>(
  input: T,
  draw: (item: Item<T>, index: any, position: number) => ReactNode,
): ReactNode[]
export function list(input: any, draw: (...args: any[]) => ReactNode): ReactNode[] {
  if (input == null) return []
  const entries =
    typeof input === 'number'
      ? Array.from({ length: input }, (_, i) => [i + 1, i])
      : typeof input[Symbol.iterator] === 'function'
        ? Array.from(input, (x, i) => [x, i])
        : Object.entries(input).map(([k, x], i) => [x, k, i])
  return entries.map((args, i) => {
    const item = draw(...args)
    return isValidElement(item) && item.key != null ? item : <Fragment key={i}>{item}</Fragment>
  })
}
export function text(value: any) {
  return value == null ? '' : typeof value === 'object' ? JSON.stringify(value) : String(value)
}
export function Dynamic({ is: Type, ...rest }: Fields) {
  if (!Type) return null
  if (typeof Type.render === 'function' && !Type.$$typeof) return cloneElement(Type.render(), rest)
  return createElement(Type, rest)
}
export function Portal({ children, to, disabled }: Fields) {
  const dest = typeof to === 'string' ? document.querySelector(to) : to
  return disabled || !dest ? children : createPortal(children, dest)
}
export function Transition({ children, tag, onEnter, onLeave, name }: Fields) {
  const node = useRef<HTMLElement | null>(null)
  const previous = useRef<ReactNode>(null)
  const [leaving, setLeaving] = useState<ReactNode>(null)
  const visible = Boolean(children)
  useLayoutEffect(() => {
    if (tag || !node.current) return
    const el = node.current
    let current = true
    if (visible) {
      if (onEnter) onEnter(el, () => {})
      else if (name && !matchMedia('(prefers-reduced-motion: reduce)').matches)
        el.animate?.([{ opacity: 0 }, { opacity: 1 }], { duration: 150 })
    } else if (onLeave) {
      setLeaving(previous.current)
      onLeave(el, () => {
        if (current) {
          previous.current = null
          setLeaving(null)
        }
      })
    }
    return () => {
      current = false
    }
  }, [visible, tag, onEnter, onLeave, name])
  useLayoutEffect(() => {
    if (visible) {
      previous.current = children
      if (leaving) setLeaving(null)
    }
  })
  if (tag) return createElement(tag, null, children)
  const content = children ?? (onLeave ? (leaving ?? previous.current) : null)
  if (!isValidElement<Fields>(content) || typeof content.type !== 'string' || content.props.ref)
    return content ?? null
  return cloneElement(content, { ref: node })
}
