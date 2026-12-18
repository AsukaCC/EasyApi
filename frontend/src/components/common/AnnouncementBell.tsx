import { LiquidButton } from '@/components/liquid'
import { ref, computed, onMounted, onBeforeUnmount, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { storeToRefs } from '@/ui/state'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import { useAppStore } from '@/stores/app'
import { useAnnouncementStore } from '@/stores/announcements'
import { formatRelativeTime, formatRelativeWithDateTime } from '@/utils/format'
import type { UserAnnouncement } from '@/types'
import Icon from '@/components/icons/Icon'
import './AnnouncementBell.css'

import * as ui from '@/ui/view'

export default ui.view('AnnouncementBell', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const announcementStore = useAnnouncementStore()

  // Configure marked
  marked.setOptions({
    breaks: true,
    gfm: true,
  })

  // Use store state (storeToRefs for reactivity)
  const { bellAnnouncements, loading } = storeToRefs(announcementStore)
  const unreadCount = computed(() => announcementStore.unreadCount)

  // Local modal state
  const isModalOpen = ref(false)
  const detailModalOpen = ref(false)
  const selectedAnnouncement = ref<UserAnnouncement | null>(null)

  // Methods
  function renderMarkdown(content: string): string {
    if (!content) return ''
    const html = marked.parse(content) as string
    return DOMPurify.sanitize(html)
  }

  function openModal() {
    isModalOpen.value = true
  }

  function closeModal() {
    isModalOpen.value = false
  }

  function openDetail(announcement: UserAnnouncement) {
    selectedAnnouncement.value = announcement
    detailModalOpen.value = true
    if (!announcement.read_at) {
      markAsRead(announcement.id)
    }
  }

  function closeDetail() {
    detailModalOpen.value = false
    selectedAnnouncement.value = null
  }

  async function markAsRead(id: string) {
    try {
      const success = await announcementStore.markAsRead(id)
      if (!success) appStore.showError(t('common.unknownError'))
      return success
    } catch (err: any) {
      appStore.showError(err?.message || t('common.unknownError'))
      return false
    }
  }

  async function markAsReadAndClose(id: string) {
    if (!(await markAsRead(id))) return
    appStore.showSuccess(t('announcements.markedAsRead'))
    closeDetail()
  }

  async function markAllAsRead() {
    try {
      await announcementStore.markAllAsRead()
      appStore.showSuccess(t('announcements.allMarkedAsRead'))
    } catch (err: any) {
      appStore.showError(err?.message || t('common.unknownError'))
    }
  }

  function handleEscape(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (detailModalOpen.value) {
        closeDetail()
      } else if (isModalOpen.value) {
        closeModal()
      }
    }
  }

  onMounted(() => {
    document.addEventListener('keydown', handleEscape)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('keydown', handleEscape)
    document.body.style.overflow = ''
  })

  watch([isModalOpen, detailModalOpen, () => announcementStore.currentPopup], ([modal, detail, popup]) => {
    document.body.style.overflow = modal || detail || popup ? 'hidden' : ''
  })

  const $ = ui.bindings({
    openModal,
    unreadCount,
    t,
    closeModal,
    markAllAsRead,
    loading,
    bellAnnouncements,
    openDetail,
    formatRelativeTime,
    isModalOpen,
    closeDetail,
    selectedAnnouncement,
    formatRelativeWithDateTime,
    renderMarkdown,
    markAsReadAndClose,
    detailModalOpen,
  })
  return () => (
    <div data-s-f6aea3e28="">
      {
        <LiquidButton
          {...ui.props({
            'data-s-f6aea3e28': '',
            variant: 'ghost',
            onClick: $.openModal,
            className: [
              'components-common-announcement-bell__action',
              {
                'components-common-announcement-bell__action-7': $.unreadCount > 0,
              },
            ],
            'aria-label': $.t('announcements.title'),
          })}
        >
          {<Icon {...ui.props({ 'data-s-f6aea3e28': '', name: 'bell', size: 'md' })} />}
          {$.unreadCount > 0 ? (
            <span data-s-f6aea3e28="" className="components-common-announcement-bell__text">
              {<span data-s-f6aea3e28="" className="components-common-announcement-bell__text-2" />}
              {<span data-s-f6aea3e28="" className="components-common-announcement-bell__text-3" />}
            </span>
          ) : null}
        </LiquidButton>
      }
      {
        <ui.Portal {...ui.props({ 'data-s-f6aea3e28': '', to: 'body' })}>
          {
            <ui.Transition {...ui.props({ 'data-s-f6aea3e28': '', name: 'modal-fade' })}>
              {$.isModalOpen ? (
                <div
                  {...ui.dom({
                    'data-s-f6aea3e28': '',
                    className: 'components-common-announcement-bell__panel modal-overlay',
                    onClick: $.closeModal,
                  })}
                >
                  {
                    <div
                      {...ui.dom({
                        'data-s-f6aea3e28': '',
                        className: 'components-common-announcement-bell__panel-2 modal-content',
                        onClick: ui.event(['stop'], () => {}),
                      })}
                    >
                      {
                        <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-3">
                          {
                            <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-4">
                              {
                                <div data-s-f6aea3e28="">
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-5"
                                    >
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-6"
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-f6aea3e28': '',
                                                name: 'bell',
                                                size: 'sm',
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <h2
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__heading"
                                        >
                                          {ui.text($.t('announcements.title'))}
                                        </h2>
                                      }
                                    </div>
                                  }
                                  {$.unreadCount > 0 ? (
                                    <p
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__description"
                                    >
                                      {
                                        <span
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__text-4"
                                        >
                                          {ui.text($.unreadCount)}
                                        </span>
                                      }{' '}
                                      {ui.text($.t('announcements.unread'))}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-5"
                                >
                                  {$.unreadCount > 0 ? (
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-f6aea3e28': '',
                                        variant: 'ghost',
                                        onClick: $.markAllAsRead,
                                        disabled: $.loading,
                                        className: 'components-common-announcement-bell__action-2',
                                      })}
                                    >
                                      {ui.text($.t('announcements.markAllRead'))}
                                    </LiquidButton>
                                  ) : null}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-f6aea3e28': '',
                                        variant: 'ghost',
                                        onClick: $.closeModal,
                                        className: 'components-common-announcement-bell__action-3',
                                        'aria-label': $.t('common.close'),
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-f6aea3e28': '', name: 'x', size: 'sm' })}
                                        />
                                      }
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-7"
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-8">
                          {$.loading ? (
                            <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-9">
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-10"
                                >
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-11"
                                    />
                                  }
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-12"
                                    />
                                  }
                                </div>
                              }
                            </div>
                          ) : $.bellAnnouncements.length > 0 ? (
                            <div data-s-f6aea3e28="">
                              {ui.list($.bellAnnouncements, (item) => (
                                <div
                                  key={item.id}
                                  {...ui.dom({
                                    'data-s-f6aea3e28': '',
                                    className: [
                                      'components-common-announcement-bell__panel-13',
                                      {
                                        'components-common-announcement-bell__panel-46': !item.read_at,
                                      },
                                    ],
                                    style: 'min-height: 72px',
                                    onClick: () => {
                                      $.openDetail(item)
                                    },
                                  })}
                                >
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-14"
                                    >
                                      {!item.read_at ? (
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-15"
                                        >
                                          {
                                            <span
                                              data-s-f6aea3e28=""
                                              className="components-common-announcement-bell__text-5"
                                            />
                                          }
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2.5',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                                                />
                                              }
                                            </svg>
                                          }
                                        </div>
                                      ) : (
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-16"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-2',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"
                                                />
                                              }
                                            </svg>
                                          }
                                        </div>
                                      )}
                                    </div>
                                  }
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-17"
                                    >
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-18"
                                        >
                                          {
                                            <h3
                                              data-s-f6aea3e28=""
                                              className="components-common-announcement-bell__heading-2"
                                            >
                                              {ui.text(item.title)}
                                            </h3>
                                          }
                                          {
                                            <div
                                              data-s-f6aea3e28=""
                                              className="components-common-announcement-bell__panel-19"
                                            >
                                              {
                                                <time
                                                  data-s-f6aea3e28=""
                                                  className="components-common-announcement-bell__time"
                                                >
                                                  {ui.text($.formatRelativeTime(item.created_at))}
                                                </time>
                                              }
                                              {!item.read_at ? (
                                                <span
                                                  data-s-f6aea3e28=""
                                                  className="components-common-announcement-bell__text-6"
                                                >
                                                  {
                                                    <span
                                                      data-s-f6aea3e28=""
                                                      className="components-common-announcement-bell__text-7"
                                                    >
                                                      {
                                                        <span
                                                          data-s-f6aea3e28=""
                                                          className="components-common-announcement-bell__text-8"
                                                        />
                                                      }
                                                      {
                                                        <span
                                                          data-s-f6aea3e28=""
                                                          className="components-common-announcement-bell__text-9"
                                                        />
                                                      }
                                                    </span>
                                                  }{' '}
                                                  {ui.text($.t('announcements.unread'))}
                                                </span>
                                              ) : null}
                                            </div>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-20"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-3',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M9 5l7 7-7 7"
                                                />
                                              }
                                            </svg>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {!item.read_at ? (
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-21"
                                    />
                                  ) : null}
                                </div>
                              ))}
                            </div>
                          ) : (
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-22"
                            >
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-23"
                                >
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-24"
                                    >
                                      {
                                        <Icon
                                          {...ui.props({
                                            'data-s-f6aea3e28': '',
                                            name: 'inbox',
                                            size: 'xl',
                                            className: 'components-common-announcement-bell__icon-4',
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-25"
                                    >
                                      {
                                        <svg
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__icon-5"
                                          fill="currentColor"
                                          viewBox="0 0 20 20"
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                fillRule: 'evenodd',
                                                d: 'M16.707 5.293a1 1 0 010 1.414l-8 8a1 1 0 01-1.414 0l-4-4a1 1 0 011.414-1.414L8 12.586l7.293-7.293a1 1 0 011.414 0z',
                                                clipRule: 'evenodd',
                                              })}
                                            />
                                          }
                                        </svg>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <p
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__description-2"
                                >
                                  {ui.text($.t('announcements.empty'))}
                                </p>
                              }
                              {
                                <p
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__description-3"
                                >
                                  {ui.text($.t('announcements.emptyDescription'))}
                                </p>
                              }
                            </div>
                          )}
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
            </ui.Transition>
          }
        </ui.Portal>
      }
      {
        <ui.Portal {...ui.props({ 'data-s-f6aea3e28': '', to: 'body' })}>
          {
            <ui.Transition {...ui.props({ 'data-s-f6aea3e28': '', name: 'modal-fade' })}>
              {$.detailModalOpen && $.selectedAnnouncement ? (
                <div
                  {...ui.dom({
                    'data-s-f6aea3e28': '',
                    className: 'components-common-announcement-bell__panel-26 modal-overlay',
                    onClick: $.closeDetail,
                  })}
                >
                  {
                    <div
                      {...ui.dom({
                        'data-s-f6aea3e28': '',
                        className: 'components-common-announcement-bell__panel-27 modal-content',
                        onClick: ui.event(['stop'], () => {}),
                      })}
                    >
                      {
                        <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-28">
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-29"
                            />
                          }
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-30"
                            />
                          }
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-31"
                            />
                          }
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-32"
                            >
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-33"
                                >
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-34"
                                    >
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-35"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-2',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                                                />
                                              }
                                            </svg>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-5"
                                        >
                                          {
                                            <span
                                              data-s-f6aea3e28=""
                                              className="components-common-announcement-bell__text-10"
                                            >
                                              {ui.text($.t('announcements.title'))}
                                            </span>
                                          }
                                          {!$.selectedAnnouncement.read_at ? (
                                            <span
                                              data-s-f6aea3e28=""
                                              className="components-common-announcement-bell__text-11"
                                            >
                                              {
                                                <span
                                                  data-s-f6aea3e28=""
                                                  className="components-common-announcement-bell__text-12"
                                                >
                                                  {
                                                    <span
                                                      data-s-f6aea3e28=""
                                                      className="components-common-announcement-bell__text-13"
                                                    />
                                                  }
                                                  {
                                                    <span
                                                      data-s-f6aea3e28=""
                                                      className="components-common-announcement-bell__text-14"
                                                    />
                                                  }
                                                </span>
                                              }{' '}
                                              {ui.text($.t('announcements.unread'))}
                                            </span>
                                          ) : null}
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <h2
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__heading-3"
                                    >
                                      {ui.text($.selectedAnnouncement.title)}
                                    </h2>
                                  }
                                  {
                                    <div
                                      data-s-f6aea3e28=""
                                      className="components-common-announcement-bell__panel-36"
                                    >
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-37"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-6',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <time data-s-f6aea3e28="">
                                              {ui.text(
                                                $.formatRelativeWithDateTime(
                                                  $.selectedAnnouncement.created_at,
                                                ),
                                              )}
                                            </time>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-37"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-6',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M15 12a3 3 0 11-6 0 3 3 0 016 0z"
                                                />
                                              }
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z"
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <span data-s-f6aea3e28="">
                                              {ui.text(
                                                $.selectedAnnouncement.read_at
                                                  ? $.t('announcements.read')
                                                  : $.t('announcements.unread'),
                                              )}
                                            </span>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-f6aea3e28': '',
                                    variant: 'ghost',
                                    onClick: $.closeDetail,
                                    className: 'components-common-announcement-bell__action-4',
                                    'aria-label': $.t('common.close'),
                                  })}
                                >
                                  {<Icon {...ui.props({ 'data-s-f6aea3e28': '', name: 'x', size: 'md' })} />}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-38">
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-10"
                            >
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-39"
                                />
                              }
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-40"
                                >
                                  {
                                    <div
                                      {...ui.dom({
                                        'data-s-f6aea3e28': '',
                                        className:
                                          'components-common-announcement-bell__panel-41 markdown-body',
                                        dangerouslySetInnerHTML: {
                                          __html: $.renderMarkdown($.selectedAnnouncement.content),
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-f6aea3e28="" className="components-common-announcement-bell__panel-42">
                          {
                            <div
                              data-s-f6aea3e28=""
                              className="components-common-announcement-bell__panel-43"
                            >
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-44"
                                >
                                  {
                                    <svg
                                      {...ui.dom({
                                        'data-s-f6aea3e28': '',
                                        className: 'components-common-announcement-bell__icon-6',
                                        fill: 'none',
                                        viewBox: '0 0 24 24',
                                        stroke: 'currentColor',
                                        strokeWidth: '2',
                                      })}
                                    >
                                      {
                                        <path
                                          data-s-f6aea3e28=""
                                          strokeLinecap="round"
                                          strokeLinejoin="round"
                                          d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
                                        />
                                      }
                                    </svg>
                                  }
                                  {
                                    <span data-s-f6aea3e28="">
                                      {ui.text(
                                        $.selectedAnnouncement.read_at
                                          ? $.t('announcements.readStatus')
                                          : $.t('announcements.markReadHint'),
                                      )}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div
                                  data-s-f6aea3e28=""
                                  className="components-common-announcement-bell__panel-45"
                                >
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-f6aea3e28': '',
                                        variant: 'ghost',
                                        onClick: $.closeDetail,
                                        className: 'components-common-announcement-bell__action-5',
                                      })}
                                    >
                                      {ui.text($.t('common.close'))}
                                    </LiquidButton>
                                  }
                                  {!$.selectedAnnouncement.read_at ? (
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-f6aea3e28': '',
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.markAsReadAndClose($.selectedAnnouncement!.id)
                                        },
                                        className: 'components-common-announcement-bell__action-6',
                                      })}
                                    >
                                      {
                                        <span
                                          data-s-f6aea3e28=""
                                          className="components-common-announcement-bell__panel-5"
                                        >
                                          {
                                            <svg
                                              {...ui.dom({
                                                'data-s-f6aea3e28': '',
                                                className: 'components-common-announcement-bell__icon-6',
                                                fill: 'none',
                                                viewBox: '0 0 24 24',
                                                stroke: 'currentColor',
                                                strokeWidth: '2',
                                              })}
                                            >
                                              {
                                                <path
                                                  data-s-f6aea3e28=""
                                                  strokeLinecap="round"
                                                  strokeLinejoin="round"
                                                  d="M5 13l4 4L19 7"
                                                />
                                              }
                                            </svg>
                                          }{' '}
                                          {ui.text($.t('announcements.markRead'))}
                                        </span>
                                      }
                                    </LiquidButton>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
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
  )
})
