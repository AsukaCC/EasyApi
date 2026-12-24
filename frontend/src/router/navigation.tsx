export interface RouteMeta {
  /**
   * Whether this route requires authentication
   * @default true
   */
  requiresAuth?: boolean

  /**
   * Whether this route requires admin role
   * @default false
   */
  requiresAdmin?: boolean

  /**
   * Page title for this route
   */
  title?: string

  /**
   * Optional breadcrumb items for navigation
   */
  breadcrumbs?: Array<{
    label: string
    to?: string
  }>

  /**
   * Icon name for this route (for sidebar navigation)
   */
  icon?: string

  /**
   * Whether to hide this route from navigation menu
   * @default false
   */
  hideInMenu?: boolean

  /**
   * Whether this route requires internal payment system to be enabled
   * @default false
   */
  requiresPayment?: boolean

  /** Availability of a personal entry, resolved by the server from its configuration. */
  userFeature?:
    | 'available-channels'
    | 'affiliate'
    | 'payment'

  /**
   * i18n key for the page title
   */
  titleKey?: string

  /**
   * i18n key for the page description
   */
  descriptionKey?: string
  [key: string]: unknown
}
import {
  createBrowserRouter,
  generatePath,
  matchRoutes,
  replace,
  Link,
  ScrollRestoration,
  useLoaderData,
} from 'react-router-dom'
import { observable, runInAction } from 'mobx'
import type { ElementType, ReactNode } from 'react'
export type LocationQuery = Record<string, string | null | (string | null)[]>
export type LocationQueryRaw = Record<
  string,
  string | number | null | undefined | (string | number | null | undefined)[]
>
type Target =
  | string
  | {
      name?: string
      path?: string
      query?: LocationQueryRaw
      hash?: string
      params?: Record<string, string | number>
      replace?: boolean
    }
export interface RouteRecordRaw {
  path: string
  alias?: string
  props?: Record<string, unknown>
  name?: string
  component?: () => Promise<{ default: ElementType }>
  redirect?: string
  omitQueryOnRedirect?: readonly string[]
  redirectQuery?: LocationQuery
  meta?: RouteMeta
}
export interface RouteLocationNormalized {
  path: string
  fullPath: string
  name?: string
  params: Record<string, string>
  query: LocationQuery
  meta: RouteMeta
  hash: string
  href: string
}
export type RouteLocationNormalizedLoaded = RouteLocationNormalized
type Guard = (
  to: RouteLocationNormalized,
  from: RouteLocationNormalized,
  next: (target?: Target) => void,
) => Promise<void>
type After = (to: RouteLocationNormalized, from: RouteLocationNormalized, failed?: boolean) => void
type Failure = (error: Error, to: RouteLocationNormalized) => void
const current = observable.object<RouteLocationNormalized>(
  { path: '/', fullPath: '/', query: {}, params: {}, meta: {}, hash: '', href: '/' },
  {},
  { deep: false },
)
export class Router {
  private history!: ReturnType<typeof createBrowserRouter>
  private guard: Guard = async (_to, _from, next) => next()
  private after: After = () => {}
  private failure: Failure = () => {}
  readonly currentRoute = { value: current }
  constructor(private routes: RouteRecordRaw[]) {}
  getRoutes() {
    return this.routes.map((r) => ({ ...r, components: { default: r.component } }))
  }
  beforeEach(fn: Guard) {
    this.guard = fn
  }
  afterEach(fn: After) {
    this.after = fn
  }
  onError(fn: Failure) {
    this.failure = fn
  }
  resolve(target: Target) {
    const options = typeof target === 'string' ? { path: target } : target
    const path = options.name
      ? generatePath(
          this.routes.find((r) => r.name === options.name)?.path ?? '/',
          Object.fromEntries(
            Object.entries(options.params ?? {}).map(([k, v]) => [k, encodeURIComponent(String(v))]),
          ),
        )
      : (options.path ?? current.path)
    const url = new URL(path, location.origin + '/')
    if (url.origin !== location.origin || url.pathname.startsWith('//'))
      throw new Error('Invalid application route')
    if (options.query) {
      url.search = ''
      for (const [key, v] of Object.entries(options.query))
        for (const item of Array.isArray(v) ? v : [v])
          if (item !== undefined) url.searchParams.append(key, String(item ?? ''))
    }
    if (options.hash) url.hash = options.hash
    const matched = matchRoutes(
      this.routes
        .flatMap((r) => (r.alias ? [r, { ...r, path: r.alias }] : [r]))
        .map((record) => ({
          path: record.path.startsWith('/:pathMatch') ? '*' : record.path,
          record,
          caseSensitive: true,
        })),
      url.pathname,
    )?.[0]
    const record = matched?.route.record
    const query: LocationQuery = Object.create(null)
    url.searchParams.forEach((v, k) => {
      const prev = query[k]
      query[k] = prev == null ? v : [prev, v].flat()
    })
    const fullPath = url.pathname + url.search + url.hash
    return {
      path: url.pathname,
      fullPath,
      href: fullPath,
      hash: url.hash,
      query,
      params: (matched?.params ?? {}) as Record<string, string>,
      name: record?.name,
      meta: record?.meta ?? {},
      record,
    }
  }
  push(t: Target) {
    return this.history.navigate(this.resolve(t).href, { replace: typeof t === 'object' && t.replace })
  }
  replace(t: Target) {
    return this.history.navigate(this.resolve(t).href, { replace: true })
  }
  back() {
    return this.history.navigate(-1)
  }
  start(App: ElementType) {
    this.history = createBrowserRouter([
      {
        id: 'application',
        path: '*',
        element: (
          <>
            <App />
            <ScrollRestoration />
          </>
        ),
        errorElement: (
          <main role="alert">
            Page unavailable. <a href="/">Home</a>
          </main>
        ),
        loader: async ({ request }) => {
          const url = new URL(request.url)
          const to = this.resolve(url.pathname + url.search)
          const from = { ...current }
          if (to.record?.redirect) {
            const query = { ...to.query, ...to.record.redirectQuery }
            for (const key of to.record.omitQueryOnRedirect ?? []) delete query[key]
            return replace(this.resolve({ path: to.record.redirect, query }).href)
          }
          try {
            let redirectTo: Target | undefined
            await this.guard(to, from, (target) => {
              redirectTo = target
            })
            if (request.signal.aborted || redirectTo) {
              this.after(to, from, true)
              return redirectTo ? replace(this.resolve(redirectTo).href) : null
            }
            const Page = (await to.record?.component?.())?.default
            if (!Page) throw new Error('Unknown page')
            if (request.signal.aborted) {
              this.after(to, from, true)
              return null
            }
            return { Page, to, from }
          } catch (e) {
            this.failure(e as Error, to)
            throw e
          }
        },
      },
    ])
    let last: unknown
    this.history.subscribe((state) => {
      if (!state.initialized || state.navigation.state !== 'idle') return
      const data = state.loaderData.application
      if (!data) return
      const { record, ...to } = data.to
      const hash = state.location.hash
      runInAction(() =>
        Object.assign(current, to, {
          hash,
          fullPath: to.path + state.location.search + hash,
          href: to.path + state.location.search + hash,
        }),
      )
      if (last !== data) {
        last = data
        this.after(data.to, data.from)
      }
    })
    return this.history
  }
}
let router: Router
export function createNavigation(routes: RouteRecordRaw[]) {
  return (router = new Router(routes))
}
export const useRoute = () => current
export const useRouter = () => router
export function RouterView() {
  const { Page, to } = useLoaderData() as { Page: ElementType; to: { record: RouteRecordRaw } }
  return <Page {...to.record.props} />
}
export function RouterLink({
  to,
  children,
  ...rest
}: {
  to: Target
  children?: ReactNode
  [key: string]: any
}) {
  return (
    <Link {...rest} to={router.resolve(to).href}>
      {children}
    </Link>
  )
}
