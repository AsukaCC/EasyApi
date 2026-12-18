import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { storeToRefs } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useAnnouncementStore } from '@/stores/announcements'
import { useAuthStore } from '@/stores/auth'
import type { UserAnnouncement } from '@/types'
import './AnnouncementBanner.css'

import * as ui from '@/ui/view'

export default ui.view('AnnouncementBanner', [], [], [], (_ctx) => {
  const DISMISSED_STORAGE_KEY = 'announcement_banner_dismissed'

  const { t } = useI18n()
  const announcementStore = useAnnouncementStore()
  const authStore = useAuthStore()
  const { bannerAnnouncements, publicBanners } = storeToRefs(announcementStore)

  // 未登录访客走公开横幅接口;登录后以用户公告列表为准(含定向公告)
  watch(
    () => authStore.isAuthenticated,
    (isAuthenticated) => {
      if (!isAuthenticated) {
        void announcementStore.fetchPublicBanners()
      }
    },
    { immediate: true },
  )

  function readDismissed(): string[] {
    try {
      const raw = sessionStorage.getItem(DISMISSED_STORAGE_KEY)
      const parsed = raw ? JSON.parse(raw) : []
      return Array.isArray(parsed) ? parsed.filter((v) => typeof v === 'string') : []
    } catch {
      return []
    }
  }

  const dismissedIds = ref<string[]>(readDismissed())

  const activeBanners = computed(() => {
    const source = authStore.isAuthenticated ? bannerAnnouncements.value : publicBanners.value
    return source.filter((a) => !dismissedIds.value.includes(a.id)).slice(0, 3)
  })

  function dismiss(id: string) {
    dismissedIds.value = [...dismissedIds.value, id]
    try {
      sessionStorage.setItem(DISMISSED_STORAGE_KEY, JSON.stringify(dismissedIds.value))
    } catch {
      // sessionStorage 不可用时仅本次生效
    }
  }

  function previewFor(announcement: UserAnnouncement): string {
    return announcement.content
      .replace(/[`*_#>[\]~]/g, '')
      .replace(/\s+/g, ' ')
      .trim()
  }

  const $ = ui.bindings({ activeBanners, t, dismiss, previewFor })
  return () =>
    $.activeBanners.length > 0 ? (
      <div data-s-72b8ae1b8="" className="announcement-float" aria-live="polite">
        {
          <ui.Transition {...ui.props({ 'data-s-72b8ae1b8': '', name: 'announcement-float' })}>
            {ui.list($.activeBanners, (announcement) => (
              <section
                key={announcement.id}
                {...ui.dom({
                  'data-s-72b8ae1b8': '',
                  className: 'announcement-float__card',
                  'aria-label': announcement.title,
                })}
              >
                {
                  <header data-s-72b8ae1b8="" className="announcement-float__header">
                    {
                      <span data-s-72b8ae1b8="" className="announcement-float__badge">
                        {<Icon {...ui.props({ 'data-s-72b8ae1b8': '', name: 'bell', size: 'sm' })} />}
                      </span>
                    }
                    {
                      <h3 data-s-72b8ae1b8="" className="announcement-float__title">
                        {ui.text(announcement.title)}
                      </h3>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-72b8ae1b8': '',
                          variant: 'ghost',
                          type: 'button',
                          className: 'announcement-float__dismiss',
                          'aria-label': $.t('common.close'),
                          title: $.t('common.close'),
                          onClick: () => {
                            $.dismiss(announcement.id)
                          },
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-72b8ae1b8': '', name: 'x', size: 'sm' })} />}
                      </LiquidButton>
                    }
                  </header>
                }
                {$.previewFor(announcement) ? (
                  <p data-s-72b8ae1b8="" className="announcement-float__content">
                    {ui.text($.previewFor(announcement))}
                  </p>
                ) : null}
              </section>
            ))}
          </ui.Transition>
        }
      </div>
    ) : null
})
