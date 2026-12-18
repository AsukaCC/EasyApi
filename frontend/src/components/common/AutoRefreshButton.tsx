import { LiquidButton } from '@/components/liquid'
import { ref, onMounted, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useFloatingPanel } from '@/composables/useFloatingPanel'

import * as ui from '@/ui/view'

export default ui.view(
  'AutoRefreshButton',
  ['enabled', 'intervalSeconds', 'countdown', 'intervals'],
  ['onUpdateEnabled', 'onUpdateInterval'],
  ['enabled'],
  (ctx) => {
    ctx.inputs<{
      enabled: boolean
      intervalSeconds: number
      countdown: number
      intervals: readonly number[]
    }>()

    ctx.events<{
      (e: 'update:enabled', value: boolean): void
      (e: 'update:interval', value: number): void
    }>()

    const { t } = useI18n()
    const showDropdown = ref(false)
    const dropdownRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, showDropdown, {
      maxWidth: 176,
      minComfortableHeight: 120,
    })

    function handleClickOutside(event: MouseEvent) {
      const target = event.target as Node
      if (dropdownRef.value?.contains(target) || panelRef.value?.contains(target)) return
      showDropdown.value = false
    }

    onMounted(() => document.addEventListener('click', handleClickOutside))
    onBeforeUnmount(() => document.removeEventListener('click', handleClickOutside))

    const $ = ui.bindings({ showDropdown, t, panelStyle })
    return () => (
      <div
        {...ui.dom({
          className: 'components-common-auto-refresh-button__panel',
          ref: ctx.attach('dropdownRef', dropdownRef),
          onKeyDown: ui.event(['esc', 'prevent', 'stop'], () => {
            $.showDropdown = false
          }),
        })}
      >
        {
          <button
            {...ui.dom({
              ref: ctx.attach('triggerRef', triggerRef),
              type: 'button',
              onClick: () => {
                $.showDropdown = !$.showDropdown
              },
              className: 'components-common-auto-refresh-button__action',
              title: $.t('common.autoRefresh.title'),
            })}
          >
            {
              <svg
                {...ui.dom({
                  className: [
                    'components-common-auto-refresh-button__icon',
                    ctx.props.enabled ? 'components-common-auto-refresh-button__icon-3' : '',
                  ],
                  xmlns: 'http://www.w3.org/2000/svg',
                  viewBox: '0 0 20 20',
                  fill: 'currentColor',
                })}
              >
                {
                  <path
                    {...ui.dom({
                      fillRule: 'evenodd',
                      d: 'M15.312 11.424a5.5 5.5 0 01-9.201 2.466l-.312-.311h2.433a.75.75 0 000-1.5H4.598a.75.75 0 00-.75.75v3.634a.75.75 0 001.5 0v-2.033l.312.312a7 7 0 0011.712-3.138.75.75 0 00-1.449-.39zm-10.624-2.848a5.5 5.5 0 019.201-2.466l.312.311H11.768a.75.75 0 000 1.5h3.634a.75.75 0 00.75-.75V3.537a.75.75 0 00-1.5 0v2.034l-.312-.312A7 7 0 002.628 8.397a.75.75 0 001.449.39z',
                      clipRule: 'evenodd',
                    })}
                  />
                }
              </svg>
            }
            {
              <span>
                {ui.text(
                  ctx.props.enabled
                    ? $.t('common.autoRefresh.countdown', {
                        seconds: ctx.props.countdown,
                      })
                    : $.t('common.autoRefresh.title'),
                )}
              </span>
            }
          </button>
        }
        {
          <ui.Portal {...ui.props({ to: 'body' })}>
            {$.showDropdown ? (
              <div
                {...ui.dom({
                  ref: ctx.attach('panelRef', panelRef),
                  style: $.panelStyle,
                  className: 'components-common-auto-refresh-button__panel-2 dropdown dropdown--portal',
                  onClick: ui.event(['stop'], () => {}),
                })}
              >
                {
                  <div className="components-common-auto-refresh-button__panel-3">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            ctx.emit('update:enabled', !ctx.props.enabled)
                          },
                          className: 'components-common-auto-refresh-button__action-2 dropdown-item',
                        })}
                      >
                        {<span>{ui.text($.t('common.autoRefresh.enable'))}</span>}
                        {ctx.props.enabled ? (
                          <svg
                            {...ui.dom({
                              className: 'components-common-auto-refresh-button__icon-2',
                              xmlns: 'http://www.w3.org/2000/svg',
                              viewBox: '0 0 20 20',
                              fill: 'currentColor',
                            })}
                          >
                            {
                              <path
                                {...ui.dom({
                                  fillRule: 'evenodd',
                                  d: 'M16.704 4.153a.75.75 0 01.143 1.052l-8 10.5a.75.75 0 01-1.127.075l-4.5-4.5a.75.75 0 011.06-1.06l3.894 3.893 7.48-9.817a.75.75 0 011.05-.143z',
                                  clipRule: 'evenodd',
                                })}
                              />
                            }
                          </svg>
                        ) : null}
                      </LiquidButton>
                    }
                    {<div className="components-common-auto-refresh-button__panel-4" />}
                    {ui.list(ctx.props.intervals, (sec) => (
                      <LiquidButton
                        key={sec}
                        {...ui.props({
                          variant: 'ghost',
                          onClick: () => {
                            ctx.emit('update:interval', sec)
                          },
                          className: 'components-common-auto-refresh-button__action-2 dropdown-item',
                        })}
                      >
                        {
                          <span>
                            {ui.text(
                              $.t('common.autoRefresh.seconds', {
                                n: sec,
                              }),
                            )}
                          </span>
                        }
                        {ctx.props.intervalSeconds === sec ? (
                          <svg
                            {...ui.dom({
                              className: 'components-common-auto-refresh-button__icon-2',
                              xmlns: 'http://www.w3.org/2000/svg',
                              viewBox: '0 0 20 20',
                              fill: 'currentColor',
                            })}
                          >
                            {
                              <path
                                {...ui.dom({
                                  fillRule: 'evenodd',
                                  d: 'M16.704 4.153a.75.75 0 01.143 1.052l-8 10.5a.75.75 0 01-1.127.075l-4.5-4.5a.75.75 0 011.06-1.06l3.894 3.893 7.48-9.817a.75.75 0 011.05-.143z',
                                  clipRule: 'evenodd',
                                })}
                              />
                            }
                          </svg>
                        ) : null}
                      </LiquidButton>
                    ))}
                  </div>
                }
              </div>
            ) : null}
          </ui.Portal>
        }
      </div>
    )
  },
)
