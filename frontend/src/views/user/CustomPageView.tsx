import { LiquidButton, buttonVariants } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { useResizeObserver } from '@/ui/browser'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { useAuthStore } from '@/stores/auth'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import { buildApiUrl } from '@/api/client'
import { buildEmbeddedUrl, detectTheme } from '@/utils/embedded-url'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import './CustomPageView.css'
import './CustomPageView1.css'

import * as ui from '@/ui/view'

export default ui.view('CustomPageView', [], [], [], (ctx) => {
  interface TocItem {
    id: string
    text: string
    level: number
  }

  const { t, locale } = useI18n()
  const route = useRoute()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const adminSettingsStore = useAdminSettingsStore()

  const loading = ref(false)
  const pageTheme = ref<'light' | 'dark'>('light')
  const renderedHtml = ref('')
  const markdownContainer = ref<HTMLElement | null>(null)
  const tocItems = ref<TocItem[]>([])
  const tocVisible = ref(typeof window !== 'undefined' ? window.innerWidth > 768 : true)
  const activeHeadingId = ref('')
  let themeObserver: MutationObserver | null = null
  let markdownRequestVersion = 0

  const embedShell = ref<HTMLElement | null>(null)
  const openButton = ref<HTMLAnchorElement | null>(null)
  const openButtonPosition = ref<{ x: number; y: number } | null>(null)
  let buttonDrag: { pointerId: number; startX: number; startY: number; x: number; y: number } | null = null
  let suppressButtonClick = false

  function setOpenButtonPosition(x: number, y: number) {
    const shell = embedShell.value
    const button = openButton.value
    if (!shell || !button) return
    openButtonPosition.value = {
      x: Math.max(0, Math.min(x, shell.clientWidth - button.offsetWidth)),
      y: Math.max(0, Math.min(y, shell.clientHeight - button.offsetHeight)),
    }
  }

  function startButtonDrag(event: PointerEvent) {
    if (event.button !== 0 || !event.isPrimary || !openButton.value) return
    const button = openButton.value
    suppressButtonClick = false
    buttonDrag = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      x: button.offsetLeft,
      y: button.offsetTop,
    }
    // Capture keeps receiving moves when the pointer crosses the embedded iframe.
    button.setPointerCapture(event.pointerId)
  }

  function moveButtonDrag(event: PointerEvent) {
    if (!buttonDrag || event.pointerId !== buttonDrag.pointerId) return
    const dx = event.clientX - buttonDrag.startX
    const dy = event.clientY - buttonDrag.startY
    if (!suppressButtonClick && Math.hypot(dx, dy) < 4) return
    suppressButtonClick = true
    setOpenButtonPosition(buttonDrag.x + dx, buttonDrag.y + dy)
    event.preventDefault()
  }

  function endButtonDrag(event: PointerEvent) {
    if (!buttonDrag || event.pointerId !== buttonDrag.pointerId) return
    buttonDrag = null
    if (openButton.value?.hasPointerCapture(event.pointerId)) {
      openButton.value.releasePointerCapture(event.pointerId)
    }
  }

  function handleOpenButtonClick(event: MouseEvent) {
    if (suppressButtonClick && event.detail !== 0) event.preventDefault()
    suppressButtonClick = false
  }

  useResizeObserver([embedShell, openButton], () => {
    if (openButtonPosition.value) {
      setOpenButtonPosition(openButtonPosition.value.x, openButtonPosition.value.y)
    }
  })

  const menuItemId = computed(() => route.params.id as string)

  const menuItem = computed(() => {
    const id = menuItemId.value
    const publicItems = appStore.cachedPublicSettings?.custom_menu_items ?? []
    const found = publicItems.find((item) => item.id === id) ?? null
    if (found) return found
    if (authStore.isAdmin) {
      return adminSettingsStore.customMenuItems.find((item) => item.id === id) ?? null
    }
    return null
  })

  const markdownSlug = computed(() => {
    const item = menuItem.value
    if (!item) return ''
    if (item.page_slug) return item.page_slug
    if (item.url?.startsWith('md:')) return item.url.slice(3)
    return ''
  })

  const isMarkdownMode = computed(() => !!markdownSlug.value)

  const embeddedUrl = computed(() => {
    if (!menuItem.value || isMarkdownMode.value) return ''
    return buildEmbeddedUrl(
      menuItem.value.url,
      authStore.user?.id,
      authStore.token,
      pageTheme.value,
      locale.value,
    )
  })

  const isValidUrl = computed(() => {
    if (isMarkdownMode.value) return false
    const url = embeddedUrl.value
    return url.startsWith('http://') || url.startsWith('https://')
  })

  function generateHeadingId(text: string, index: number): string {
    const base = text
      .toLowerCase()
      .replace(/[^\w一-鿿]+/g, '-')
      .replace(/^-+|-+$/g, '')
    return base ? `${base}-${index}` : `heading-${index}`
  }

  function isRelativeMarkdownAsset(src: string): boolean {
    const trimmed = src.trim()
    if (
      !trimmed ||
      /^[a-z][a-z0-9+.-]*:/i.test(trimmed) ||
      trimmed.startsWith('//') ||
      trimmed.startsWith('/')
    ) {
      return false
    }
    const [pathPart] = trimmed.split(/([?#].*)/, 2)
    return pathPart
      .split('/')
      .filter((part) => part && part !== '.')
      .every((part) => part !== '..' && !part.includes('\\'))
  }

  function buildPageImageUrl(slug: string, src: string): string {
    const trimmed = src.trim()
    const [pathPart, suffix = ''] = trimmed.split(/([?#].*)/, 2)
    const encodedPath = pathPart
      .split('/')
      .filter((part) => part && part !== '.')
      .map((part) => encodeURIComponent(part))
      .join('/')
    return buildApiUrl(`/pages/${encodeURIComponent(slug)}/images/${encodedPath}${suffix}`)
  }

  async function fetchAndRenderMarkdown(slug: string) {
    const version = ++markdownRequestVersion
    loading.value = true
    tocItems.value = []
    activeHeadingId.value = ''
    try {
      const resp = await fetch(buildApiUrl(`/pages/${encodeURIComponent(slug)}`), {
        headers: authStore.token ? { Authorization: `Bearer ${authStore.token}` } : {},
      })
      if (version !== markdownRequestVersion) return
      if (!resp.ok) {
        renderedHtml.value = `<p class="views-user-custom-page-view__description-2">${t('common.pageNotFound')}</p>`
        return
      }
      let raw = await resp.text()
      if (version !== markdownRequestVersion) return

      raw = raw.replace(/!\[([^\]]*)\]\(([^)]+)\)/g, (match, alt, src) =>
        isRelativeMarkdownAsset(src) ? `![${alt}](${buildPageImageUrl(slug, src)})` : match,
      )

      const html = marked.parse(raw) as string
      const sanitized = DOMPurify.sanitize(html, {
        ADD_TAGS: ['iframe'],
        ADD_ATTR: ['allowfullscreen', 'frameborder', 'src'],
      })

      // Inject IDs into headings and build TOC
      const toc: TocItem[] = []
      let headingIndex = 0
      const withIds = sanitized.replace(
        /<(h[1-4])[^>]*>(.*?)<\/h[1-4]>/gi,
        (_, tag: string, content: string) => {
          const level = parseInt(tag[1])
          const text = content.replace(/<[^>]+>/g, '').trim()
          const id = generateHeadingId(text, headingIndex++)
          toc.push({ id, text, level })
          return `<${tag} id="${id}">${content}</${tag}>`
        },
      )

      renderedHtml.value = withIds
      tocItems.value = toc
    } catch {
      if (version === markdownRequestVersion) {
        renderedHtml.value = '<p class="views-user-custom-page-view__description-2">Failed to load page</p>'
      }
    } finally {
      if (version === markdownRequestVersion) {
        loading.value = false
        await nextTick()
        await nextTick()
        if (version === markdownRequestVersion) injectCopyButtons()
      }
    }
  }

  function scrollToHeading(id: string) {
    const container = markdownContainer.value
    if (!container) return
    const el = container.querySelector(`#${CSS.escape(id)}`)
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' })
      activeHeadingId.value = id
      if (window.innerWidth <= 640) {
        tocVisible.value = false
      }
    }
  }

  let scrollRafId = 0
  function onContentScroll() {
    if (scrollRafId) return
    scrollRafId = requestAnimationFrame(() => {
      scrollRafId = 0
      const container = markdownContainer.value
      if (!container || tocItems.value.length === 0) return

      const containerRect = container.getBoundingClientRect()
      let current = ''

      for (const item of tocItems.value) {
        const el = container.querySelector(`#${CSS.escape(item.id)}`) as HTMLElement | null
        if (el) {
          const elRect = el.getBoundingClientRect()
          if (elRect.top - containerRect.top <= 100) {
            current = item.id
          }
        }
      }
      activeHeadingId.value = current
    })
  }

  function injectCopyButtons() {
    const container = markdownContainer.value
    if (!container) return

    container.querySelectorAll('pre').forEach((pre) => {
      if (pre.querySelector('.copy-btn')) return
      const btn = document.createElement('button')
      btn.className = 'copy-btn'
      btn.textContent = t('customPage.copyCode')
      btn.addEventListener('click', async () => {
        const code = pre.querySelector('code')?.textContent ?? pre.textContent ?? ''
        try {
          await navigator.clipboard.writeText(code)
          btn.textContent = t('customPage.copiedCode')
          setTimeout(() => {
            btn.textContent = t('customPage.copyCode')
          }, 2000)
        } catch {
          btn.textContent = t('customPage.copyCodeFailed')
          setTimeout(() => {
            btn.textContent = t('customPage.copyCode')
          }, 2000)
        }
      })
      pre.style.position = 'relative'
      pre.appendChild(btn)
    })
  }

  watch(
    markdownSlug,
    (slug) => {
      if (slug) {
        fetchAndRenderMarkdown(slug)
      } else {
        markdownRequestVersion++
        loading.value = false
        renderedHtml.value = ''
        tocItems.value = []
      }
    },
    { immediate: true },
  )

  onMounted(async () => {
    pageTheme.value = detectTheme()

    if (typeof document !== 'undefined') {
      themeObserver = new MutationObserver(() => {
        pageTheme.value = detectTheme()
      })
      themeObserver.observe(document.documentElement, {
        attributes: true,
        attributeFilter: ['class'],
      })
    }

    if (appStore.publicSettingsLoaded) return
    loading.value = true
    try {
      await appStore.fetchPublicSettings()
    } finally {
      loading.value = false
    }
  })

  onUnmounted(() => {
    markdownRequestVersion++
    if (themeObserver) {
      themeObserver.disconnect()
      themeObserver = null
    }
  })

  const $ = ui.bindings({
    loading,
    t,
    menuItem,
    tocVisible,
    tocItems,
    activeHeadingId,
    scrollToHeading,
    renderedHtml,
    onContentScroll,
    isMarkdownMode,
    isValidUrl,
    embeddedUrl,
    openButtonPosition,
    startButtonDrag,
    moveButtonDrag,
    endButtonDrag,
    handleOpenButtonClick,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-19cf86278': '' })}>
      {
        <div data-s-19cf86278="" className="custom-page-layout">
          {
            <div data-s-19cf86278="" className="views-user-custom-page-view__panel card">
              {$.loading ? (
                <LoadingState {...ui.props({ 'data-s-19cf86278': '', variant: 'page' })} />
              ) : !$.menuItem ? (
                <div data-s-19cf86278="" className="views-user-custom-page-view__panel-4">
                  {
                    <div data-s-19cf86278="" className="views-user-custom-page-view__panel-5">
                      {
                        <div data-s-19cf86278="" className="views-user-custom-page-view__panel-6">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-19cf86278': '',
                                name: 'link',
                                size: 'lg',
                                className: 'views-user-custom-page-view__icon',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <h3 data-s-19cf86278="" className="views-user-custom-page-view__heading">
                          {ui.text($.t('customPage.notFoundTitle'))}
                        </h3>
                      }
                      {
                        <p data-s-19cf86278="" className="views-user-custom-page-view__description">
                          {ui.text($.t('customPage.notFoundDesc'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : $.isMarkdownMode ? (
                <div data-s-19cf86278="" className="views-user-custom-page-view__panel-7">
                  {
                    <aside
                      {...ui.dom({ 'data-s-19cf86278': '', hidden: !$.tocVisible, className: 'toc-sidebar' })}
                    >
                      {
                        <div data-s-19cf86278="" className="toc-header">
                          {
                            <span data-s-19cf86278="" className="toc-title">
                              {ui.text($.t('customPage.tableOfContents'))}
                            </span>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-19cf86278': '',
                                variant: 'ghost',
                                className: 'toc-close-btn',
                                onClick: () => {
                                  $.tocVisible = false
                                },
                              })}
                            >
                              {
                                <svg
                                  {...ui.dom({
                                    'data-s-19cf86278': '',
                                    xmlns: 'http://www.w3.org/2000/svg',
                                    width: '16',
                                    height: '16',
                                    viewBox: '0 0 24 24',
                                    fill: 'none',
                                    stroke: 'currentColor',
                                    strokeWidth: '2',
                                    strokeLinecap: 'round',
                                    strokeLinejoin: 'round',
                                  })}
                                >
                                  {<path data-s-19cf86278="" d="M15 18l-6-6 6-6" />}
                                </svg>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <nav data-s-19cf86278="" className="toc-nav">
                          {ui.list($.tocItems, (item) => (
                            <a
                              key={item.id}
                              {...ui.dom({
                                'data-s-19cf86278': '',
                                href: '#' + item.id,
                                className: [
                                  'toc-item',
                                  [
                                    `toc-level-${item.level}`,
                                    {
                                      'toc-active': $.activeHeadingId === item.id,
                                    },
                                  ],
                                ],
                                onClick: ui.event(['prevent'], () => {
                                  $.scrollToHeading(item.id)
                                }),
                              })}
                            >
                              {ui.text(item.text)}
                            </a>
                          ))}
                        </nav>
                      }
                    </aside>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-19cf86278': '',
                        hidden: !(!$.tocVisible && $.tocItems.length > 0),
                        className: 'toc-toggle-btn',
                        onClick: () => {
                          $.tocVisible = true
                        },
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            'data-s-19cf86278': '',
                            xmlns: 'http://www.w3.org/2000/svg',
                            width: '16',
                            height: '16',
                            viewBox: '0 0 24 24',
                            fill: 'none',
                            stroke: 'currentColor',
                            strokeWidth: '2',
                            strokeLinecap: 'round',
                            strokeLinejoin: 'round',
                          })}
                        >
                          {<path data-s-19cf86278="" d="M3 12h18M3 6h18M3 18h18" />}
                        </svg>
                      }
                      {
                        <span data-s-19cf86278="" className="views-user-custom-page-view__text">
                          {ui.text($.t('customPage.tableOfContents'))}
                        </span>
                      }
                    </button>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-19cf86278': '',
                        ref: ctx.attach('markdownContainer', markdownContainer),
                        className: 'views-user-custom-page-view__panel-8 card-body markdown-page-content',
                        dangerouslySetInnerHTML: { __html: $.renderedHtml },
                        onScroll: $.onContentScroll,
                      })}
                    />
                  }
                </div>
              ) : !$.isValidUrl ? (
                <div data-s-19cf86278="" className="views-user-custom-page-view__panel-4">
                  {
                    <div data-s-19cf86278="" className="views-user-custom-page-view__panel-5">
                      {
                        <div data-s-19cf86278="" className="views-user-custom-page-view__panel-6">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-19cf86278': '',
                                name: 'link',
                                size: 'lg',
                                className: 'views-user-custom-page-view__icon',
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <h3 data-s-19cf86278="" className="views-user-custom-page-view__heading">
                          {ui.text($.t('customPage.notConfiguredTitle'))}
                        </h3>
                      }
                      {
                        <p data-s-19cf86278="" className="views-user-custom-page-view__description">
                          {ui.text($.t('customPage.notConfiguredDesc'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : (
                <div
                  {...ui.dom({
                    'data-s-19cf86278': '',
                    ref: ctx.attach('embedShell', embedShell),
                    className: 'custom-embed-shell',
                  })}
                >
                  {
                    <a
                      {...ui.dom({
                        'data-s-19cf86278': '',
                        ref: ctx.attach('openButton', openButton),
                        href: $.embeddedUrl,
                        target: '_blank',
                        rel: 'noopener noreferrer',
                        className: buttonVariants({ variant: 'outline', size: 'sm', className: 'custom-open-fab' }),
                        style: $.openButtonPosition
                          ? {
                              left: `${$.openButtonPosition.x}px`,
                              top: `${$.openButtonPosition.y}px`,
                              right: 'auto',
                            }
                          : undefined,
                        onPointerDown: $.startButtonDrag,
                        onPointerMove: $.moveButtonDrag,
                        onPointerUp: $.endButtonDrag,
                        onPointerCancel: $.endButtonDrag,
                        onLostpointercapture: $.endButtonDrag,
                        onDragStart: ui.event(['prevent'], () => {}),
                        onClick: $.handleOpenButtonClick,
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-19cf86278': '',
                            name: 'externalLink',
                            size: 'sm',
                            className: 'views-user-custom-page-view__icon-2',
                            strokeWidth: 2,
                          })}
                        />
                      }{' '}
                      {ui.text($.t('customPage.openInNewTab'))}
                    </a>
                  }
                  {
                    <iframe
                      {...ui.dom({
                        'data-s-19cf86278': '',
                        src: $.embeddedUrl,
                        className: 'custom-embed-frame',
                        allowFullScreen: true,
                      })}
                    />
                  }
                </div>
              )}
            </div>
          }
        </div>
      }
    </AppLayout>
  )
})
