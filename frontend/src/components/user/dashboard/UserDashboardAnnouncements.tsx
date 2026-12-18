import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, ref } from '@/ui/state'
import { storeToRefs } from '@/ui/state'
import { useI18n } from '@/i18n'
import AnnouncementPopup from '@/components/common/AnnouncementPopup'
import Icon from '@/components/icons/Icon'
import { useAnnouncementStore } from '@/stores/announcements'
import { formatRelativeWithDateTime } from '@/utils/format'
import type { UserAnnouncement } from '@/types'
import './UserDashboardAnnouncements.css'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardAnnouncements', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const announcementStore = useAnnouncementStore()
  const { dashboardAnnouncements, dashboardUnreadCount, loading } = storeToRefs(announcementStore)
  const selectedAnnouncement = ref<UserAnnouncement | null>(null)

  const latestAnnouncements = computed(() => dashboardAnnouncements.value.slice(0, 3))
  const unreadCount = dashboardUnreadCount

  function openAnnouncement(announcement: UserAnnouncement) {
    selectedAnnouncement.value = announcement
    if (!announcement.read_at) {
      void announcementStore.markAsRead(announcement.id)
    }
  }

  onMounted(() => {
    void announcementStore.fetchAnnouncements()
  })

  const $ = ui.bindings({
    t,
    unreadCount,
    loading,
    latestAnnouncements,
    openAnnouncement,
    formatRelativeWithDateTime,
    selectedAnnouncement,
  })
  return () => (
    <>
      {
        <section
          {...ui.dom({
            'data-s-711bfc492': '',
            className: 'dashboard-announcements card',
            'aria-label': $.t('dashboard.announcementCenter.title'),
          })}
        >
          {
            <header data-s-711bfc492="" className="dashboard-announcements__header">
              {
                <div data-s-711bfc492="" className="dashboard-announcements__title-group">
                  {
                    <span data-s-711bfc492="" className="dashboard-announcements__icon">
                      {<Icon {...ui.props({ 'data-s-711bfc492': '', name: 'bell', size: 'md' })} />}
                    </span>
                  }
                  {
                    <div data-s-711bfc492="">
                      {
                        <h2 data-s-711bfc492="" className="dashboard-announcements__title">
                          {ui.text($.t('dashboard.announcementCenter.title'))}
                        </h2>
                      }
                      {
                        <p data-s-711bfc492="" className="dashboard-announcements__description">
                          {ui.text($.t('dashboard.announcementCenter.description'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {$.unreadCount > 0 ? (
                <span data-s-711bfc492="" className="dashboard-announcements__unread">
                  {ui.text(
                    $.t('dashboard.announcementCenter.unread', {
                      count: $.unreadCount,
                    }),
                  )}
                </span>
              ) : null}
            </header>
          }
          {$.loading ? (
            <LoadingState
              {...ui.props({
                'data-s-711bfc492': '',
                variant: 'section',
                size: 'md',
                className: 'dashboard-announcements__state',
              })}
            />
          ) : $.latestAnnouncements.length === 0 ? (
            <div data-s-711bfc492="" className="dashboard-announcements__state">
              {<Icon {...ui.props({ 'data-s-711bfc492': '', name: 'inbox', size: 'lg' })} />}
              {<span data-s-711bfc492="">{ui.text($.t('announcements.emptyDescription'))}</span>}
            </div>
          ) : (
            <div data-s-711bfc492="" className="dashboard-announcements__list">
              {ui.list($.latestAnnouncements, (announcement) => (
                <LiquidButton
                  key={announcement.id}
                  {...ui.props({
                    'data-s-711bfc492': '',
                    variant: 'ghost',
                    type: 'button',
                    className: 'dashboard-announcements__item',
                    onClick: () => {
                      $.openAnnouncement(announcement)
                    },
                  })}
                >
                  {!announcement.read_at ? (
                    <span data-s-711bfc492="" className="dashboard-announcements__dot" />
                  ) : null}
                  {
                    <span data-s-711bfc492="" className="dashboard-announcements__item-main">
                      {
                        <span data-s-711bfc492="" className="dashboard-announcements__item-title">
                          {ui.text(announcement.title)}
                        </span>
                      }
                      {
                        <time data-s-711bfc492="" className="dashboard-announcements__time">
                          {ui.text($.formatRelativeWithDateTime(announcement.created_at))}
                        </time>
                      }
                    </span>
                  }
                  {
                    <Icon
                      {...ui.props({
                        'data-s-711bfc492': '',
                        name: 'chevronRight',
                        size: 'sm',
                        className: 'dashboard-announcements__arrow',
                      })}
                    />
                  }
                </LiquidButton>
              ))}
            </div>
          )}
        </section>
      }
      {$.selectedAnnouncement ? (
        <AnnouncementPopup
          {...ui.props({
            'data-s-711bfc492': '',
            announcement: $.selectedAnnouncement,
            preview: true,
            onClose: () => {
              $.selectedAnnouncement = null
            },
          })}
        />
      ) : null}
    </>
  )
})
