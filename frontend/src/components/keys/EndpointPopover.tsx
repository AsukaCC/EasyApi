import { LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useClipboard } from '@/composables/useClipboard'
import type { CustomEndpoint } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('EndpointPopover', ['apiBaseUrl', 'customEndpoints'], [], [], (ctx) => {
  const props = ctx.inputs<{
    apiBaseUrl: string
    customEndpoints: CustomEndpoint[]
  }>()

  const { t } = useI18n()
  const { copyToClipboard } = useClipboard()
  const copiedEndpoint = ref<string | null>(null)

  let copiedResetTimer: number | undefined

  const allEndpoints = computed(() => {
    const items: Array<{ name: string; endpoint: string; description: string; isDefault: boolean }> = []
    if (props.apiBaseUrl) {
      items.push({
        name: t('keys.endpoints.title'),
        endpoint: props.apiBaseUrl,
        description: '',
        isDefault: true,
      })
    }
    for (const ep of props.customEndpoints) {
      items.push({ ...ep, isDefault: false })
    }
    return items
  })

  async function copy(url: string) {
    const success = await copyToClipboard(url, t('keys.endpoints.copied'))
    if (!success) return

    copiedEndpoint.value = url
    if (copiedResetTimer !== undefined) {
      window.clearTimeout(copiedResetTimer)
    }
    copiedResetTimer = window.setTimeout(() => {
      if (copiedEndpoint.value === url) {
        copiedEndpoint.value = null
      }
    }, 1800)
  }

  function tooltipHint(endpoint: string): string {
    return copiedEndpoint.value === endpoint
      ? t('keys.endpoints.copiedHint')
      : t('keys.endpoints.clickToCopy')
  }

  function speedTestUrl(endpoint: string): string {
    return `https://www.tcptest.cn/http/${encodeURIComponent(endpoint)}`
  }

  onBeforeUnmount(() => {
    if (copiedResetTimer !== undefined) {
      window.clearTimeout(copiedResetTimer)
    }
  })

  const $ = ui.bindings({ allEndpoints, t, tooltipHint, copy, copiedEndpoint, speedTestUrl })
  return () =>
    $.allEndpoints.length > 0 ? (
      <div className="components-keys-endpoint-popover__panel">
        {ui.list($.allEndpoints, (item, index) => (
          <div key={index} className="components-keys-endpoint-popover__panel-2">
            {<span className="components-keys-endpoint-popover__text">{ui.text(item.name)}</span>}
            {item.isDefault ? (
              <span className="components-keys-endpoint-popover__text-2">
                {ui.text($.t('keys.endpoints.default'))}
              </span>
            ) : null}
            {<span className="components-keys-endpoint-popover__text-3">{'|'}</span>}
            {
              <div className="components-keys-endpoint-popover__panel-3">
                {
                  <div className="components-keys-endpoint-popover__panel-4 glass-popover">
                    {item.description ? (
                      <p className="components-keys-endpoint-popover__description">
                        {ui.text(item.description)}
                      </p>
                    ) : null}
                    {
                      <p
                        {...ui.dom({
                          className: [
                            'components-keys-endpoint-popover__description-2',
                            item.description ? 'components-keys-endpoint-popover__description-3' : '',
                          ],
                        })}
                      >
                        {<span className="components-keys-endpoint-popover__text-4" />}{' '}
                        {ui.text($.tooltipHint(item.endpoint))}
                      </p>
                    }
                    {<div className="components-keys-endpoint-popover__panel-5" />}
                  </div>
                }
                {
                  <code
                    {...ui.dom({
                      className: 'components-keys-endpoint-popover__code',
                      role: 'button',
                      tabIndex: '0',
                      onClick: () => {
                        $.copy(item.endpoint)
                      },
                      onKeyDown: ui.chain(
                        ui.event(['enter', 'prevent'], () => {
                          $.copy(item.endpoint)
                        }),
                        ui.event(['space', 'prevent'], () => {
                          $.copy(item.endpoint)
                        }),
                      ),
                    })}
                  >
                    {ui.text(item.endpoint)}
                  </code>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-keys-endpoint-popover__action',
                        $.copiedEndpoint === item.endpoint
                          ? 'components-keys-endpoint-popover__action-2'
                          : 'components-keys-endpoint-popover__action-3',
                      ],
                      'aria-label': $.tooltipHint(item.endpoint),
                      onClick: () => {
                        $.copy(item.endpoint)
                      },
                    })}
                  >
                    {$.copiedEndpoint === item.endpoint ? (
                      <svg
                        {...ui.dom({
                          className: 'components-keys-endpoint-popover__icon',
                          fill: 'none',
                          viewBox: '0 0 24 24',
                          stroke: 'currentColor',
                          strokeWidth: '2.2',
                        })}
                      >
                        {<path strokeLinecap="round" strokeLinejoin="round" d="M5 13l4 4L19 7" />}
                      </svg>
                    ) : (
                      <svg
                        {...ui.dom({
                          className: 'components-keys-endpoint-popover__icon',
                          fill: 'none',
                          viewBox: '0 0 24 24',
                          stroke: 'currentColor',
                          strokeWidth: '2',
                        })}
                      >
                        {
                          <path
                            strokeLinecap="round"
                            strokeLinejoin="round"
                            d="M8 16H6a2 2 0 01-2-2V6a2 2 0 012-2h8a2 2 0 012 2v2m-6 12h8a2 2 0 002-2v-8a2 2 0 00-2-2h-8a2 2 0 00-2 2v8a2 2 0 002 2z"
                          />
                        }
                      </svg>
                    )}
                  </LiquidButton>
                }
                {
                  <a
                    {...ui.dom({
                      href: $.speedTestUrl(item.endpoint),
                      target: '_blank',
                      rel: 'noopener noreferrer',
                      className: 'components-keys-endpoint-popover__link',
                      title: $.t('keys.endpoints.speedTest'),
                    })}
                  >
                    {
                      <svg
                        {...ui.dom({
                          className: 'components-keys-endpoint-popover__icon',
                          fill: 'none',
                          viewBox: '0 0 24 24',
                          stroke: 'currentColor',
                          strokeWidth: '2',
                        })}
                      >
                        {<path strokeLinecap="round" strokeLinejoin="round" d="M13 10V3L4 14h7v7l9-11h-7z" />}
                      </svg>
                    }
                  </a>
                }
              </div>
            }
          </div>
        ))}
      </div>
    ) : null
})
