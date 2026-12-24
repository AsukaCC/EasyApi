import { ref } from '@/ui/state'

type LocaleCode = 'en' | 'zh'
type LocaleNamespace = 'core' | 'app' | 'admin' | 'adminAccessKeys' | 'monitor' | 'mcp'
type LocaleMessages = Record<string, any>

const LOCALE_KEY = 'easysub2api_locale'
const LEGACY_LOCALE_KEY = 'sub2api_locale'
const DEFAULT_LOCALE: LocaleCode = 'en'

const namespaceLoaders: Record<
  LocaleCode,
  Record<LocaleNamespace, () => Promise<{ default: LocaleMessages }>>
> = {
  en: {
    core: () => import('./locales/en/core'),
    mcp: () => import('./locales/en/mcp'),
    app: () => import('./locales/en/app'),
    admin: () => import('./locales/en/admin'),
    adminAccessKeys: () => import('./locales/en/adminAccessKeys'),
    monitor: () => import('./locales/en/channelMonitorV2'),
  },
  zh: {
    core: () => import('./locales/zh/core'),
    mcp: () => import('./locales/zh/mcp'),
    app: () => import('./locales/zh/app'),
    admin: () => import('./locales/zh/admin'),
    adminAccessKeys: () => import('./locales/zh/adminAccessKeys'),
    monitor: () => import('./locales/zh/channelMonitorV2'),
  },
}

const CORE_ONLY_PATHS = new Set([
  '/',
  '/home',
  '/login',
  '/register',
  '/forgot-password',
  '/reset-password',
  '/email-verify',
  '/setup',
])

const CORE_ONLY_PREFIXES = ['/oauth', '/wechat', '/dingtalk', '/oidc']

function isLocaleCode(value: string): value is LocaleCode {
  return value === 'en' || value === 'zh'
}

function getDefaultLocale(): LocaleCode {
  const saved = localStorage.getItem(LOCALE_KEY) ?? localStorage.getItem(LEGACY_LOCALE_KEY)
  if (saved && isLocaleCode(saved)) {
    localStorage.setItem(LOCALE_KEY, saved)
    localStorage.removeItem(LEGACY_LOCALE_KEY)
    return saved
  }

  const browserLang = navigator.language.toLowerCase()
  if (browserLang.startsWith('zh')) {
    return 'zh'
  }

  return DEFAULT_LOCALE
}

const locale = ref(getDefaultLocale())
const dictionary: Record<LocaleCode, LocaleMessages> = { en: {}, zh: {} }
const version = ref(0)
function lookup(key: string, lang: LocaleCode): any {
  void version.value
  return key.split('.').reduce((obj, k) => obj?.[k], dictionary[lang])
}
function merge(target: LocaleMessages, source: LocaleMessages) {
  for (const [key, value] of Object.entries(source)) {
    if (value && typeof value === 'object' && !Array.isArray(value)) merge((target[key] ??= {}), value)
    else target[key] = value
  }
}
export function translate(key: string, args?: any, choice?: any): string {
  let message = lookup(key, locale.value) ?? lookup(key, DEFAULT_LOCALE)
  if (typeof message !== 'string') return typeof args === 'string' ? args : key
  const count =
    typeof args === 'number' ? args : typeof choice === 'number' ? choice : (args?.count ?? args?.n)
  if (typeof count === 'number' && message.includes('|')) {
    const forms = message.split('|').map((s: string) => s.trim())
    message = forms[forms.length === 2 ? Number(count !== 1) : count === 0 ? 0 : count === 1 ? 1 : 2]
  }
  return message.replace(
    /\{(?:'([^']*)'|([\w.-]+))\}/g,
    (_: string, literal: string, k: string) =>
      literal ?? args?.[k] ?? (['n', 'count'].includes(k) ? count : '') ?? '',
  )
}
export const i18n = {
  global: {
    locale,
    t: translate,
    te: (k: string) => lookup(k, locale.value) != null,
    getLocaleMessage(lang: LocaleCode): Readonly<LocaleMessages> {
      return dictionary[lang]
    },
    mergeLocaleMessage(lang: LocaleCode, source: LocaleMessages) {
      merge(dictionary[lang], source)
      version.value++
    },
  },
}
export const useI18n = () => i18n.global

const loadedNamespaces = new Map<LocaleCode, Set<LocaleNamespace>>()

function namespacesForPath(path: string): LocaleNamespace[] {
  const namespaces = new Set<LocaleNamespace>(['core', 'mcp'])
  const isAdmin = path.startsWith('/admin')
  const isMonitor = path.includes('monitor') || path.includes('channel-status')
  const isCoreOnly =
    CORE_ONLY_PATHS.has(path) ||
    CORE_ONLY_PREFIXES.some((prefix) => path === prefix || path.startsWith(`${prefix}/`))

  if (isAdmin) {
    namespaces.add('app')
    namespaces.add('admin')
    namespaces.add('adminAccessKeys')
  }
  // The personal usage view shares filters, columns and chart labels with traffic reports.
  if (path === '/usage') namespaces.add('admin')
  if (isMonitor) {
    namespaces.add('app')
    namespaces.add('monitor')
  }
  if (!isCoreOnly && !isAdmin && !isMonitor) {
    namespaces.add('app')
  }

  return [...namespaces]
}

async function loadNamespace(locale: LocaleCode, namespace: LocaleNamespace): Promise<void> {
  const loaded = loadedNamespaces.get(locale) ?? new Set<LocaleNamespace>()
  loadedNamespaces.set(locale, loaded)
  if (loaded.has(namespace)) {
    return
  }

  const module = await namespaceLoaders[locale][namespace]()
  const messages =
    namespace === 'admin' || namespace === 'adminAccessKeys' || namespace === 'mcp'
      ? { [namespace]: module.default }
      : module.default
  i18n.global.mergeLocaleMessage(locale, messages)
  loaded.add(namespace)
  loadedNamespaces.set(locale, loaded)
}

export async function ensureRouteMessages(path: string, locale: LocaleCode = getLocale()): Promise<void> {
  await Promise.all(namespacesForPath(path).map((namespace) => loadNamespace(locale, namespace)))
}

export async function loadLocaleMessages(locale: LocaleCode): Promise<void> {
  await loadNamespace(locale, 'core')
}

export async function initI18n(): Promise<void> {
  const current = getLocale()
  await loadNamespace(current, 'core')
  document.documentElement.setAttribute('lang', current)
}

export async function setLocale(locale: string): Promise<void> {
  if (!isLocaleCode(locale)) {
    return
  }

  const previous = loadedNamespaces.get(getLocale())
  const needed = new Set<LocaleNamespace>(['core'])
  previous?.forEach((namespace) => needed.add(namespace))

  const { default: router } = await import('@/router')
  namespacesForPath(router.currentRoute.value.path).forEach((namespace) => needed.add(namespace))

  await Promise.all([...needed].map((namespace) => loadNamespace(locale, namespace)))
  i18n.global.locale.value = locale
  localStorage.setItem(LOCALE_KEY, locale)
  document.documentElement.setAttribute('lang', locale)

  // 同步更新浏览器页签标题，使其跟随语言切换
  const { resolveRouteDocumentTitle } = await import('@/router/title')
  const { useAppStore } = await import('@/stores/app')
  const { useAuthStore } = await import('@/stores/auth')
  const { useAdminSettingsStore } = await import('@/stores/adminSettings')
  const route = router.currentRoute.value
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const adminSettingsStore = useAdminSettingsStore()
  const customMenuItems = [
    ...(appStore.cachedPublicSettings?.custom_menu_items ?? []),
    ...(authStore.isAdmin ? adminSettingsStore.customMenuItems : []),
  ]
  document.title = resolveRouteDocumentTitle(route, appStore.siteName, customMenuItems)
}

export function getLocale(): LocaleCode {
  const current = i18n.global.locale.value
  return isLocaleCode(current) ? current : DEFAULT_LOCALE
}

export const availableLocales = [
  { code: 'en', name: 'English', flag: '🇺🇸' },
  { code: 'zh', name: '中文', flag: '🇨🇳' },
] as const

export default i18n
