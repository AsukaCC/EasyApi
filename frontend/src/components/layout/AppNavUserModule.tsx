import { LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, onMounted, ref, watch } from '@/ui/state'
import { useRoute, useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import { useAppStore, useAuthStore, useOnboardingStore } from '@/stores'
import LocaleSwitcher from '@/components/common/LocaleSwitcher'
import SubscriptionProgressMini from '@/components/common/SubscriptionProgressMini'
import Icon from '@/components/icons/Icon'
import { sanitizeUrl } from '@/utils/url'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import { formatPoints } from '@/utils/format'
import { clearCustomBackground, hasCustomBackground, setCustomBackground } from '@/utils/customBackground'
import {
  THEME_ACCENT_PRESETS,
  applyResolvedThemeAccent,
  applyThemeAccent,
  clearStoredThemeAccent,
  resolveThemeAccent,
  setStoredThemeAccent,
} from '@/utils/themeAccent'
import { RouterLink } from '@/router/navigation'
import './AppNavUserModule.css'

import * as ui from '@/ui/view'

export default ui.view('AppNavUserModule', [], [], [], (ctx) => {
  const route = useRoute()
  const router = useRouter()
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const onboardingStore = useOnboardingStore()

  const user = computed(() => authStore.user)
  const dropdownOpen = ref(false)
  const dropdownRef = ref<HTMLElement | null>(null)
  const triggerRef = ref<HTMLButtonElement | null>(null)
  const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, dropdownOpen, {
    maxWidth: 288,
    maxHeightRatio: 0.85,
    minComfortableHeight: 260,
    zIndex: 50,
  })
  const isDark = ref(document.documentElement.classList.contains('dark'))
  const accentOpen = ref(false)
  const accentTriggerRef = ref<HTMLButtonElement | null>(null)
  const { panelRef: accentPanelRef, style: accentPanelStyle } = useFloatingPanel(
    accentTriggerRef,
    accentOpen,
    {
      maxWidth: 148,
      minComfortableHeight: 96,
      zIndex: 60,
    },
  )
  const themeAccentPresets = THEME_ACCENT_PRESETS
  const currentAccent = ref(resolveThemeAccent(appStore.cachedPublicSettings?.theme_accent))
  const contactInfo = computed(() => appStore.contactInfo)
  const docUrl = computed(() => sanitizeUrl(appStore.docUrl))
  const avatarUrl = computed(() => user.value?.avatar_url?.trim() || '')
  const availableBalance = computed(
    () => Number(user.value?.available_balance ?? 0) - Number(user.value?.overdraft_amount ?? 0),
  )
  const balanceAvailableText = computed(() => t('common.balance'))
  const showOnboardingButton = computed(() => !authStore.isSimpleMode && user.value?.role === 'admin')

  const userInitials = computed(() => {
    if (!user.value) return ''
    const source = user.value.username || user.value.email?.split('@')[0] || ''
    return source.substring(0, 2).toUpperCase()
  })

  const displayName = computed(() => user.value?.username || user.value?.email?.split('@')[0] || '')
  function toggleTheme(): void {
    isDark.value = !isDark.value
    document.documentElement.classList.toggle('dark', isDark.value)
    localStorage.setItem('theme', isDark.value ? 'dark' : 'light')
  }

  function selectAccent(value: string): void {
    currentAccent.value = setStoredThemeAccent(value)
    applyThemeAccent(currentAccent.value)
    accentOpen.value = false
  }

  function resetAccent(): void {
    clearStoredThemeAccent()
    currentAccent.value = applyResolvedThemeAccent(appStore.cachedPublicSettings?.theme_accent)
    accentOpen.value = false
  }

  const backgroundFileInput = ref<HTMLInputElement | null>(null)
  const customBgActive = ref(hasCustomBackground())

  function triggerBackgroundUpload(): void {
    backgroundFileInput.value?.click()
  }

  async function handleBackgroundFileChange(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    try {
      await setCustomBackground(file)
      customBgActive.value = true
    } catch {
      appStore.showToast('error', t('nav.backgroundSaveFailed'))
    }
  }

  function handleResetBackground(): void {
    clearCustomBackground()
    customBgActive.value = false
  }

  function toggleDropdown(): void {
    dropdownOpen.value = !dropdownOpen.value
  }

  function closeDropdown(): void {
    dropdownOpen.value = false
    accentOpen.value = false
  }

  async function handleLogout(): Promise<void> {
    closeDropdown()
    try {
      await authStore.logout()
    } catch (error) {
      console.error('Logout error:', error)
    }
    await router.push('/login')
  }

  function handleReplayGuide(): void {
    closeDropdown()
    onboardingStore.replay()
  }

  function handleClickOutside(event: MouseEvent): void {
    const target = event.target as Node
    if (
      dropdownRef.value?.contains(target) ||
      panelRef.value?.contains(target) ||
      accentPanelRef.value?.contains(target)
    )
      return
    closeDropdown()
  }

  function handleDocumentKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') closeDropdown()
  }

  watch(() => route.fullPath, closeDropdown)

  onMounted(() => {
    document.addEventListener('click', handleClickOutside)
    document.addEventListener('keydown', handleDocumentKeydown)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleClickOutside)
    document.removeEventListener('keydown', handleDocumentKeydown)
  })

  const $ = ui.bindings({
    closeDropdown,
    dropdownOpen,
    t,
    toggleDropdown,
    avatarUrl,
    displayName,
    userInitials,
    formatPoints,
    availableBalance,
    panelStyle,
    user,
    balanceAvailableText,
    isDark,
    toggleTheme,
    accentOpen,
    currentAccent,
    accentPanelStyle,
    themeAccentPresets,
    selectAccent,
    resetAccent,
    triggerBackgroundUpload,
    handleResetBackground,
    customBgActive,
    handleBackgroundFileChange,
    docUrl,
    authStore,
    contactInfo,
    handleReplayGuide,
    showOnboardingButton,
    handleLogout,
  })
  return () =>
    $.user ? (
      <div
        {...ui.dom({
          'data-s-e559dee4d': '',
          ref: ctx.attach('dropdownRef', dropdownRef),
          className: 'components-layout-app-nav-user-module__panel',
          onKeyDown: ui.event(['esc', 'prevent', 'stop'], $.closeDropdown),
        })}
      >
        {
          <button
            {...ui.dom({
              'data-s-e559dee4d': '',
              ref: ctx.attach('triggerRef', triggerRef),
              type: 'button',
              className: ['app-nav-user-trigger', $.dropdownOpen && 'app-nav-user-trigger-open'],
              'aria-label': $.t('common.userMenu'),
              'aria-expanded': $.dropdownOpen,
              'aria-controls': 'app-nav-user-menu',
              'aria-haspopup': 'menu',
              onClick: $.toggleDropdown,
              onKeyDown: ui.event(['escape'], $.closeDropdown),
            })}
          >
            {
              <span data-s-e559dee4d="" className="app-nav-user-avatar">
                {$.avatarUrl ? (
                  <img
                    {...ui.dom({
                      'data-s-e559dee4d': '',
                      src: $.avatarUrl,
                      alt: $.displayName,
                      className: 'components-layout-app-nav-user-module__image',
                    })}
                  />
                ) : (
                  <span data-s-e559dee4d="">{ui.text($.userInitials)}</span>
                )}
              </span>
            }
            {
              <span data-s-e559dee4d="" className="components-layout-app-nav-user-module__text">
                {
                  <span data-s-e559dee4d="" className="components-layout-app-nav-user-module__text-2">
                    {ui.text($.displayName)}
                  </span>
                }
                {
                  <span data-s-e559dee4d="" className="components-layout-app-nav-user-module__text-3">
                    {ui.text($.formatPoints($.availableBalance))}
                  </span>
                }
              </span>
            }
            {
              <Icon
                {...ui.props({
                  'data-s-e559dee4d': '',
                  name: 'chevronDown',
                  size: 'xs',
                  className: [
                    'components-layout-app-nav-user-module__icon',
                    $.dropdownOpen && 'components-layout-app-nav-user-module__icon-3',
                  ],
                })}
              />
            }
          </button>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-e559dee4d': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-e559dee4d': '', name: 'nav-user-dropdown' })}>
                {$.dropdownOpen ? (
                  <div
                    {...ui.dom({
                      'data-s-e559dee4d': '',
                      ref: ctx.attach('panelRef', panelRef),
                      id: 'app-nav-user-menu',
                      className: 'dropdown app-nav-user-dropdown',
                      style: $.panelStyle,
                      role: 'menu',
                      onClick: ui.event(['stop'], () => {}),
                    })}
                  >
                    {
                      <div data-s-e559dee4d="" className="components-layout-app-nav-user-module__panel-3">
                        {
                          <span
                            data-s-e559dee4d=""
                            className="components-layout-app-nav-user-module__text-4 app-nav-user-avatar"
                          >
                            {$.avatarUrl ? (
                              <img
                                {...ui.dom({
                                  'data-s-e559dee4d': '',
                                  src: $.avatarUrl,
                                  alt: $.displayName,
                                  className: 'components-layout-app-nav-user-module__image',
                                })}
                              />
                            ) : (
                              <span data-s-e559dee4d="">{ui.text($.userInitials)}</span>
                            )}
                          </span>
                        }
                        {
                          <span data-s-e559dee4d="" className="components-layout-app-nav-user-module__text-5">
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-6"
                              >
                                {ui.text($.displayName)}
                              </span>
                            }
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-7"
                              >
                                {ui.text($.user.email)}
                              </span>
                            }
                          </span>
                        }
                        {
                          <span data-s-e559dee4d="" className="components-layout-app-nav-user-module__text-8">
                            {ui.text($.t('admin.users.roles.' + $.user.role))}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div
                        data-s-e559dee4d=""
                        className="components-layout-app-nav-user-module__panel-4 app-nav-user-balance-section"
                      >
                        {
                          <div data-s-e559dee4d="" className="components-layout-app-nav-user-module__panel-5">
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-9"
                              >
                                {ui.text($.balanceAvailableText)}
                              </span>
                            }
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-10"
                              >
                                {ui.text($.formatPoints($.availableBalance))}
                              </span>
                            }
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-9 app-nav-user-bonus"
                              >
                                {ui.text($.t('common.bonusBalance'))}
                                {': '}
                                {ui.text($.formatPoints($.user.bonus_balance ?? 0))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <SubscriptionProgressMini
                            {...ui.props({
                              'data-s-e559dee4d': '',
                              className: 'app-nav-user-balance-subscription',
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div data-s-e559dee4d="" className="components-layout-app-nav-user-module__panel-8">
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-e559dee4d': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'app-nav-user-tool',
                              title: $.isDark ? $.t('nav.lightMode') : $.t('nav.darkMode'),
                              'aria-label': $.isDark ? $.t('nav.lightMode') : $.t('nav.darkMode'),
                              onClick: $.toggleTheme,
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-e559dee4d': '',
                                  name: $.isDark ? 'sun' : 'moon',
                                  size: 'sm',
                                })}
                              />
                            }
                          </LiquidButton>
                        }
                        {
                          <div data-s-e559dee4d="" className="theme-accent-picker">
                            {
                              <button
                                {...ui.dom({
                                  'data-s-e559dee4d': '',
                                  ref: ctx.attach('accentTriggerRef', accentTriggerRef),
                                  type: 'button',
                                  className: 'app-nav-user-tool',
                                  title: $.t('nav.themeAccent'),
                                  'aria-label': $.t('nav.themeAccent'),
                                  'aria-expanded': $.accentOpen,
                                  onClick: ui.event(['stop'], () => {
                                    $.accentOpen = !$.accentOpen
                                  }),
                                })}
                              >
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-e559dee4d': '',
                                      className: 'theme-accent-dot',
                                      style: {
                                        background: $.currentAccent,
                                      },
                                    })}
                                  />
                                }
                              </button>
                            }
                            {
                              <ui.Portal {...ui.props({ 'data-s-e559dee4d': '', to: 'body' })}>
                                {$.accentOpen ? (
                                  <div
                                    {...ui.dom({
                                      'data-s-e559dee4d': '',
                                      ref: ctx.attach('accentPanelRef', accentPanelRef),
                                      className: 'theme-accent-menu dropdown',
                                      style: $.accentPanelStyle,
                                      onClick: ui.event(['stop'], () => {}),
                                    })}
                                  >
                                    {ui.list($.themeAccentPresets, (preset) => (
                                      <button
                                        key={preset.id}
                                        {...ui.dom({
                                          'data-s-e559dee4d': '',
                                          type: 'button',
                                          className: [
                                            'theme-swatch',
                                            {
                                              'theme-swatch--active': $.currentAccent === preset.value,
                                            },
                                          ],
                                          style: {
                                            '--swatch': preset.value,
                                          },
                                          'aria-label': preset.id,
                                          onClick: () => {
                                            $.selectAccent(preset.value)
                                          },
                                        })}
                                      />
                                    ))}
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          'data-s-e559dee4d': '',
                                          variant: 'ghost',
                                          type: 'button',
                                          className: 'dropdown-item',
                                          onClick: $.resetAccent,
                                        })}
                                      >
                                        {ui.text($.t('nav.themeAccentReset'))}
                                      </LiquidButton>
                                    }
                                  </div>
                                ) : null}
                              </ui.Portal>
                            }
                          </div>
                        }
                        {
                          <LiquidButton
                            {...ui.props({
                              'data-s-e559dee4d': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'app-nav-user-tool',
                              title: $.t('nav.customBackground'),
                              'aria-label': $.t('nav.customBackground'),
                              onClick: $.triggerBackgroundUpload,
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-e559dee4d': '', name: 'photo', size: 'sm' })} />}
                          </LiquidButton>
                        }
                        {$.customBgActive ? (
                          <LiquidButton
                            {...ui.props({
                              'data-s-e559dee4d': '',
                              variant: 'ghost',
                              type: 'button',
                              className: 'app-nav-user-tool',
                              title: $.t('nav.resetBackground'),
                              'aria-label': $.t('nav.resetBackground'),
                              onClick: $.handleResetBackground,
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-e559dee4d': '', name: 'refresh', size: 'sm' })} />}
                          </LiquidButton>
                        ) : null}
                        {
                          <input
                            {...ui.dom({
                              'data-s-e559dee4d': '',
                              ref: ctx.attach('backgroundFileInput', backgroundFileInput),
                              type: 'file',
                              accept: 'image/*',
                              className: 'components-layout-app-nav-user-module__field',
                              onNativeChange: $.handleBackgroundFileChange,
                            })}
                          />
                        }
                        {<LocaleSwitcher {...ui.props({ 'data-s-e559dee4d': '' })} />}
                        {$.docUrl ? (
                          <a
                            {...ui.dom({
                              'data-s-e559dee4d': '',
                              href: $.docUrl,
                              target: '_blank',
                              rel: 'noopener noreferrer',
                              className: 'app-nav-user-tool',
                              title: $.t('nav.docs'),
                              'aria-label': $.t('nav.docs'),
                            })}
                          >
                            {<Icon {...ui.props({ 'data-s-e559dee4d': '', name: 'book', size: 'sm' })} />}
                          </a>
                        ) : null}
                      </div>
                    }
                    {
                      <RouterLink
                        {...ui.props({
                          'data-s-e559dee4d': '',
                          to: '/profile',
                          className: 'dropdown-item',
                          role: 'menuitem',
                          onClick: $.closeDropdown,
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-e559dee4d': '', name: 'user', size: 'sm' })} />}{' '}
                        {ui.text($.t('nav.profile'))}
                      </RouterLink>
                    }
                    {$.authStore.isAdmin ? (
                      <a
                        {...ui.dom({
                          'data-s-e559dee4d': '',
                          href: 'https://github.com/AsukaCC/EasySub2api',
                          target: '_blank',
                          rel: 'noopener noreferrer',
                          className: 'dropdown-item',
                          role: 'menuitem',
                          onClick: $.closeDropdown,
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-e559dee4d': '', name: 'externalLink', size: 'sm' })} />}{' '}
                        {ui.text($.t('nav.github'))}
                      </a>
                    ) : null}
                    {$.contactInfo ? (
                      <div data-s-e559dee4d="" className="components-layout-app-nav-user-module__panel-9">
                        {
                          <div
                            data-s-e559dee4d=""
                            className="components-layout-app-nav-user-module__panel-10"
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-e559dee4d': '',
                                  name: 'chat',
                                  size: 'xs',
                                  className: 'components-layout-app-nav-user-module__icon-2',
                                })}
                              />
                            }
                            {
                              <span
                                data-s-e559dee4d=""
                                className="components-layout-app-nav-user-module__text-13"
                              >
                                {ui.text($.t('common.contactSupport'))}
                                {': '}
                                {ui.text($.contactInfo)}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    ) : null}
                    {
                      <div data-s-e559dee4d="" className="app-nav-user-footer">
                        {$.showOnboardingButton ? (
                          <button
                            {...ui.dom({
                              'data-s-e559dee4d': '',
                              type: 'button',
                              className: 'dropdown-item',
                              role: 'menuitem',
                              onClick: $.handleReplayGuide,
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({ 'data-s-e559dee4d': '', name: 'questionCircle', size: 'sm' })}
                              />
                            }{' '}
                            {ui.text($.t('onboarding.restartTour'))}
                          </button>
                        ) : null}
                        {
                          <button
                            {...ui.dom({
                              'data-s-e559dee4d': '',
                              type: 'button',
                              className: 'dropdown-item app-nav-user-logout',
                              role: 'menuitem',
                              onClick: $.handleLogout,
                            })}
                          >
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-e559dee4d': '',
                                  name: 'login',
                                  size: 'sm',
                                  className: 'components-layout-app-nav-user-module__icon-3',
                                })}
                              />
                            }{' '}
                            {ui.text($.t('nav.logout'))}
                          </button>
                        }
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
      </div>
    ) : null
})
