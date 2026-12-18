import { ref, computed, nextTick, onMounted, onBeforeUnmount, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { setLocale, availableLocales } from '@/i18n'
import './LocaleSwitcher.css'

import * as ui from '@/ui/view'

export default ui.view('LocaleSwitcher', [], [], [], (ctx) => {
  const { locale, t } = useI18n()

  const isOpen = ref(false)
  const dropdownRef = ref<HTMLElement | null>(null)
  const triggerRef = ref<HTMLButtonElement | null>(null)
  const menuRef = ref<HTMLElement | null>(null)
  const menuPlacement = ref<'bottom' | 'top'>('bottom')
  const menuStyle = ref<Record<string, string>>({})
  const switching = ref(false)

  const menuWidth = 176
  const menuEstimatedHeight = 92
  const menuGap = 8
  const viewportPadding = 8

  const currentLocaleCode = computed(() => locale.value)
  const currentLocale = computed(() => availableLocales.find((l) => l.code === locale.value))

  function toggleDropdown() {
    isOpen.value = !isOpen.value
  }

  function updateMenuPosition() {
    const trigger = triggerRef.value
    if (!trigger) return

    const rect = trigger.getBoundingClientRect()
    const width = Math.min(menuWidth, Math.max(0, window.innerWidth - viewportPadding * 2))
    const height = menuRef.value?.offsetHeight || menuEstimatedHeight
    const spaceBelow = window.innerHeight - rect.bottom - menuGap - viewportPadding
    const spaceAbove = rect.top - menuGap - viewportPadding
    const opensUp = spaceBelow < height && spaceAbove > spaceBelow
    const availableHeight = Math.max(0, opensUp ? spaceAbove : spaceBelow)
    const visibleHeight = Math.min(height, availableHeight)
    const left = Math.min(
      Math.max(viewportPadding, rect.right - width),
      Math.max(viewportPadding, window.innerWidth - viewportPadding - width),
    )
    const top = opensUp
      ? Math.max(viewportPadding, rect.top - menuGap - visibleHeight)
      : Math.min(rect.bottom + menuGap, window.innerHeight - viewportPadding - visibleHeight)

    menuPlacement.value = opensUp ? 'top' : 'bottom'
    menuStyle.value = {
      left: `${left}px`,
      top: `${top}px`,
      width: `${width}px`,
      maxHeight: `${availableHeight}px`,
    }
  }

  function closeDropdown(restoreFocus = false) {
    isOpen.value = false
    if (restoreFocus) {
      void nextTick(() => triggerRef.value?.focus())
    }
  }

  async function selectLocale(code: string) {
    if (switching.value || code === currentLocaleCode.value) {
      closeDropdown(true)
      return
    }
    switching.value = true
    try {
      await setLocale(code)
      window.location.reload()
    } finally {
      switching.value = false
      closeDropdown(true)
    }
  }

  function handleClickOutside(event: MouseEvent) {
    const target = event.target as Node
    if (dropdownRef.value?.contains(target) || menuRef.value?.contains(target)) return
    closeDropdown()
  }

  watch(isOpen, (open) => {
    if (open) {
      updateMenuPosition()
      void nextTick(updateMenuPosition)
      window.addEventListener('resize', updateMenuPosition)
      window.addEventListener('scroll', updateMenuPosition, true)
    } else {
      window.removeEventListener('resize', updateMenuPosition)
      window.removeEventListener('scroll', updateMenuPosition, true)
    }
  })

  onMounted(() => {
    document.addEventListener('click', handleClickOutside)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleClickOutside)
    window.removeEventListener('resize', updateMenuPosition)
    window.removeEventListener('scroll', updateMenuPosition, true)
  })

  const $ = ui.bindings({
    closeDropdown,
    toggleDropdown,
    switching,
    isOpen,
    currentLocale,
    currentLocaleCode,
    t,
    menuPlacement,
    menuStyle,
    availableLocales,
    selectLocale,
  })
  return () => (
    <div
      {...ui.dom({
        'data-s-2c39e34e9': '',
        ref: ctx.attach('dropdownRef', dropdownRef),
        className: 'locale-switcher',
        onKeyDown: ui.event(['esc', 'prevent', 'stop'], () => {
          $.closeDropdown(true)
        }),
      })}
    >
      {
        <button
          {...ui.dom({
            'data-s-2c39e34e9': '',
            ref: ctx.attach('triggerRef', triggerRef),
            type: 'button',
            onClick: $.toggleDropdown,
            disabled: $.switching,
            className: [
              'locale-trigger',
              {
                'locale-trigger-open': $.isOpen,
              },
            ],
            title: `Language: ${$.currentLocale?.name ?? $.currentLocaleCode}`,
            'aria-label': `${$.t('common.language')}: ${$.currentLocale?.name ?? $.currentLocaleCode}`,
            'aria-haspopup': 'menu',
            'aria-expanded': $.isOpen,
          })}
        >
          {
            <Icon
              {...ui.props({
                'data-s-2c39e34e9': '',
                name: 'globe',
                size: 'sm',
                className: 'components-common-locale-switcher__icon',
              })}
            />
          }
          {
            <span
              data-s-2c39e34e9=""
              className="components-common-locale-switcher__text locale-current locale-current-full"
            >
              {ui.text($.currentLocale?.name)}
            </span>
          }
          {
            <span data-s-2c39e34e9="" className="locale-current locale-current-compact" aria-hidden="true">
              {ui.text($.currentLocaleCode.toUpperCase())}
            </span>
          }
          {
            <Icon
              {...ui.props({
                'data-s-2c39e34e9': '',
                name: 'chevronDown',
                size: 'xs',
                className: [
                  'locale-chevron',
                  {
                    'components-common-locale-switcher__icon-3': $.isOpen,
                  },
                ],
              })}
            />
          }
        </button>
      }
      {
        <ui.Portal {...ui.props({ 'data-s-2c39e34e9': '', to: 'body' })}>
          {
            <ui.Transition {...ui.props({ 'data-s-2c39e34e9': '', name: 'dropdown' })}>
              {$.isOpen ? (
                <div
                  {...ui.dom({
                    'data-s-2c39e34e9': '',
                    ref: ctx.attach('menuRef', menuRef),
                    className: [
                      'locale-menu dropdown dropdown--portal',
                      {
                        'locale-menu-top': $.menuPlacement === 'top',
                      },
                    ],
                    style: $.menuStyle,
                    role: 'menu',
                    'aria-label': $.t('common.language'),
                    onClick: ui.event(['stop'], () => {}),
                    onKeyDown: ui.event(['esc', 'prevent', 'stop'], () => {
                      $.closeDropdown(true)
                    }),
                  })}
                >
                  {ui.list($.availableLocales, (locale) => (
                    <button
                      key={locale.code}
                      {...ui.dom({
                        'data-s-2c39e34e9': '',
                        type: 'button',
                        disabled: $.switching,
                        onClick: () => {
                          $.selectLocale(locale.code)
                        },
                        className: [
                          'locale-option dropdown-item',
                          {
                            'locale-option-active': locale.code === $.currentLocaleCode,
                          },
                        ],
                        role: 'menuitemradio',
                        'aria-checked': locale.code === $.currentLocaleCode,
                      })}
                    >
                      {
                        <span
                          {...ui.dom({
                            'data-s-2c39e34e9': '',
                            className: [
                              'locale-option-code',
                              {
                                'locale-option-code-active': locale.code === $.currentLocaleCode,
                              },
                            ],
                          })}
                        >
                          {ui.text(locale.code.toUpperCase())}
                        </span>
                      }
                      {
                        <span data-s-2c39e34e9="" className="components-common-locale-switcher__text-2">
                          {ui.text(locale.name)}
                        </span>
                      }
                      {
                        <span data-s-2c39e34e9="" className="components-common-locale-switcher__text-3">
                          {locale.code === $.currentLocaleCode ? (
                            <Icon
                              {...ui.props({
                                'data-s-2c39e34e9': '',
                                name: 'check',
                                size: 'sm',
                                className: 'components-common-locale-switcher__icon-2',
                              })}
                            />
                          ) : null}
                        </span>
                      }
                    </button>
                  ))}
                </div>
              ) : null}
            </ui.Transition>
          }
        </ui.Portal>
      }
    </div>
  )
})
