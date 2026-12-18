import { LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import Icon from '@/components/icons/Icon'
import { useAnnouncementStore } from '@/stores/announcements'
import { formatRelativeWithDateTime } from '@/utils/format'
import type { Announcement, UserAnnouncement } from '@/types'
import './AnnouncementPopup.css'

import * as ui from '@/ui/view'

export default ui.view('AnnouncementPopup', ['announcement', 'preview'], ['onClose'], [], (ctx) => {
  type PreviewAnnouncement = Pick<Announcement | UserAnnouncement, 'title' | 'content' | 'created_at'>

  const props = ctx.defaults<{
    announcement?: PreviewAnnouncement | null
    preview?: boolean
  }>({
    announcement: null,
    preview: false,
  })

  const emit = ctx.events<{
    close: []
  }>()

  const { t } = useI18n()
  const announcementStore = useAnnouncementStore()
  const displayedAnnouncement = computed(() =>
    props.preview ? props.announcement : announcementStore.currentPopup,
  )

  marked.setOptions({
    breaks: true,
    gfm: true,
  })

  const renderedContent = computed(() => {
    const content = displayedAnnouncement.value?.content
    if (!content) return ''
    const html = marked.parse(content) as string
    return DOMPurify.sanitize(html)
  })

  function handleDismiss() {
    if (props.preview) {
      emit('close')
      return
    }
    announcementStore.dismissPopup()
  }

  // Manage body overflow — only set, never unset (bell component handles restore)
  watch(
    displayedAnnouncement,
    (popup) => {
      if (popup) {
        document.body.style.overflow = 'hidden'
      } else if (props.preview) {
        document.body.style.overflow = ''
      }
    },
    { immediate: true },
  )

  onBeforeUnmount(() => {
    if (props.preview) {
      document.body.style.overflow = ''
    }
  })

  const $ = ui.bindings({
    displayedAnnouncement,
    t,
    formatRelativeWithDateTime,
    handleDismiss,
    renderedContent,
  })
  return () => (
    <ui.Portal {...ui.props({ 'data-s-486b7f251': '', to: 'body' })}>
      {
        <ui.Transition {...ui.props({ 'data-s-486b7f251': '', name: 'popup-fade' })}>
          {$.displayedAnnouncement ? (
            <div
              {...ui.dom({
                'data-s-486b7f251': '',
                className: 'announcement-popup modal-overlay',
                role: 'dialog',
                'aria-modal': 'true',
                'aria-label': $.displayedAnnouncement.title,
              })}
            >
              {
                <div
                  {...ui.dom({
                    'data-s-486b7f251': '',
                    className: 'announcement-popup__dialog modal-content modal-content--normal',
                    onClick: ui.event(['stop'], () => {}),
                  })}
                >
                  {
                    <header data-s-486b7f251="" className="announcement-popup__header">
                      {
                        <div data-s-486b7f251="" className="announcement-popup__meta">
                          {
                            <span data-s-486b7f251="" className="announcement-popup__badge">
                              {<Icon {...ui.props({ 'data-s-486b7f251': '', name: 'bell', size: 'md' })} />}
                            </span>
                          }
                          {
                            <div data-s-486b7f251="" className="announcement-popup__meta-text">
                              {
                                <div data-s-486b7f251="" className="announcement-popup__kicker">
                                  {<span data-s-486b7f251="">{ui.text($.t('announcements.title'))}</span>}
                                  {!ctx.props.preview ? (
                                    <span data-s-486b7f251="" className="announcement-popup__unread">
                                      {
                                        <span
                                          data-s-486b7f251=""
                                          className="announcement-popup__unread-dot"
                                          aria-hidden="true"
                                        />
                                      }{' '}
                                      {ui.text($.t('announcements.unread'))}
                                    </span>
                                  ) : null}
                                </div>
                              }
                              {
                                <time data-s-486b7f251="" className="announcement-popup__time">
                                  {ui.text($.formatRelativeWithDateTime($.displayedAnnouncement.created_at))}
                                </time>
                              }
                            </div>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-486b7f251': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'announcement-popup__close',
                            'aria-label': $.t('common.close'),
                            title: $.t('common.close'),
                            onClick: $.handleDismiss,
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-486b7f251': '', name: 'x', size: 'md' })} />}
                        </LiquidButton>
                      }
                    </header>
                  }
                  {
                    <div data-s-486b7f251="" className="announcement-popup__body">
                      {
                        <h2 data-s-486b7f251="" className="announcement-popup__title">
                          {ui.text($.displayedAnnouncement.title)}
                        </h2>
                      }
                      {
                        <div
                          {...ui.dom({
                            'data-s-486b7f251': '',
                            className: 'announcement-popup__content markdown-body',
                            dangerouslySetInnerHTML: { __html: $.renderedContent },
                          })}
                        />
                      }
                    </div>
                  }
                  {
                    <footer data-s-486b7f251="" className="announcement-popup__footer">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-486b7f251': '',
                            'data-testid': 'announcement-popup-dismiss',
                            className: 'btn btn-primary announcement-popup__confirm',
                            onClick: $.handleDismiss,
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-486b7f251': '',
                                name: ctx.props.preview ? 'x' : 'checkCircle',
                                size: 'md',
                              })}
                            />
                          }{' '}
                          {ui.text(ctx.props.preview ? $.t('common.close') : $.t('announcements.markRead'))}
                        </LiquidButton>
                      }
                    </footer>
                  }
                </div>
              }
            </div>
          ) : null}
        </ui.Transition>
      }
    </ui.Portal>
  )
})
