import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, nextTick } from '@/ui/state'
import { useI18n } from '@/i18n'
import './HelpTooltip.css'
import './HelpTooltip1.css'

import * as ui from '@/ui/view'

export default ui.view('HelpTooltip', ['content', 'trigger', 'widthClass'], [], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.defaults<{
    content?: string
    trigger?: 'hover' | 'click'
    widthClass?: string
  }>({
    trigger: 'hover',
    widthClass: 'w-64',
  })

  const show = ref(false)
  const triggerRef = useTemplateRef<HTMLElement>('trigger')
  const tooltipRef = useTemplateRef<HTMLElement>('tooltip')
  const tooltipStyle = ref({ top: '0px', left: '0px' })
  const tooltipZIndex = computed(() => {
    const trigger = triggerRef.value
    if (trigger?.closest('.modal-overlay, [role="dialog"]')) {
      return 'var(--z-tooltip)'
    }
    return 'var(--z-dropdown)'
  })

  function openTooltip() {
    show.value = true
    nextTick(updatePosition)
  }

  function closeTooltip() {
    show.value = false
  }

  function onEnter() {
    if (props.trigger !== 'hover') return
    openTooltip()
  }

  function onLeave() {
    if (props.trigger !== 'hover') return
    closeTooltip()
  }

  function onFocusIn() {
    if (props.trigger !== 'hover') return
    openTooltip()
  }

  function onFocusOut() {
    if (props.trigger !== 'hover') return
    closeTooltip()
  }

  function onClick(event: MouseEvent) {
    if (props.trigger !== 'click') return
    event.stopPropagation()
    if (show.value) {
      closeTooltip()
      return
    }
    openTooltip()
  }

  function onDocumentClick(event: MouseEvent) {
    if (props.trigger !== 'click' || !show.value) return
    const target = event.target as Node | null
    if (!target) return
    if (triggerRef.value?.contains(target) || tooltipRef.value?.contains(target)) return
    closeTooltip()
  }

  function onDocumentKeydown(event: KeyboardEvent) {
    if (props.trigger !== 'click') return
    if (event.key === 'Escape') {
      closeTooltip()
    }
  }

  function onViewportChange() {
    if (!show.value) return
    updatePosition()
  }

  function updatePosition() {
    const el = triggerRef.value
    if (!el) return
    const rect = el.getBoundingClientRect()
    tooltipStyle.value = {
      top: `${rect.top}px`,
      left: `${rect.left + rect.width / 2}px`,
    }
  }

  onMounted(() => {
    document.addEventListener('click', onDocumentClick, true)
    document.addEventListener('keydown', onDocumentKeydown)
    window.addEventListener('resize', onViewportChange)
    window.addEventListener('scroll', onViewportChange, true)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', onDocumentClick, true)
    document.removeEventListener('keydown', onDocumentKeydown)
    window.removeEventListener('resize', onViewportChange)
    window.removeEventListener('scroll', onViewportChange, true)
  })

  const $ = ui.bindings({
    onEnter,
    onLeave,
    onFocusIn,
    onFocusOut,
    onClick,
    show,
    props,
    tooltipStyle,
    tooltipZIndex,
    t,
    closeTooltip,
  })
  return () => (
    <div
      {...ui.dom({
        'data-s-aa9c20162': '',
        ref: ctx.attach('trigger'),
        className: 'help-tooltip',
        tabIndex: '0',
        onMouseEnter: $.onEnter,
        onMouseLeave: $.onLeave,
        onFocus: $.onFocusIn,
        onBlur: $.onFocusOut,
        onClick: $.onClick,
      })}
    >
      {ctx.slot('trigger', { 'data-s-aa9c20162': '' }, () => (
        <svg
          {...ui.dom({
            'data-s-aa9c20162': '',
            className: 'help-tooltip__icon',
            fill: 'none',
            viewBox: '0 0 24 24',
            stroke: 'currentColor',
            strokeWidth: '2',
          })}
        >
          {
            <path
              data-s-aa9c20162=""
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
            />
          }
        </svg>
      ))}
      {
        <ui.Portal {...ui.props({ 'data-s-aa9c20162': '', to: 'body' })}>
          {
            <div
              {...ui.dom({
                'data-s-aa9c20162': '',
                ref: ctx.attach('tooltip'),
                hidden: !$.show,
                role: 'tooltip',
                className: ['help-tooltip-popover glass-popover', $.props.widthClass],
                style: {
                  top: `calc(${$.tooltipStyle.top} - 8px)`,
                  left: $.tooltipStyle.left,
                  zIndex: $.tooltipZIndex,
                },
              })}
            >
              {$.props.trigger === 'click' ? (
                <button
                  {...ui.dom({
                    'data-s-aa9c20162': '',
                    type: 'button',
                    className: 'help-tooltip-popover__close',
                    'aria-label': $.t('common.close'),
                    onClick: ui.event(['stop'], $.closeTooltip),
                  })}
                >
                  {
                    <svg
                      {...ui.dom({
                        'data-s-aa9c20162': '',
                        className: 'help-tooltip-popover__close-icon',
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                        strokeWidth: '2',
                      })}
                    >
                      {
                        <path
                          data-s-aa9c20162=""
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          d="M6 18L18 6M6 6l12 12"
                        />
                      }
                    </svg>
                  }
                </button>
              ) : null}
              {ctx.slot('default', { 'data-s-aa9c20162': '' }, () => ui.text(ctx.props.content))}
              {<div data-s-aa9c20162="" className="help-tooltip-popover__arrow" />}
            </div>
          }
        </ui.Portal>
      }
    </div>
  )
})
