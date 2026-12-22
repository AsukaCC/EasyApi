import { LiquidInput } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import HelpTooltip from '@/components/common/HelpTooltip'

import * as ui from '@/ui/view'

export default ui.view(
  'UpstreamRequestIdHeaderField',
  ['modelValue', 'platform', 'type'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      platform?: string
      type?: string
    }>()

    const model = ctx.model<string>('modelValue', { default: '' })
    const { t } = useI18n()

    interface HeaderExample {
      label: string
      header: string
      note?: string
    }

    const OFFICIAL_REQUEST_ID_HEADERS: Record<string, { platform: string; header: string }> = {
      openai: { platform: 'OpenAI', header: 'x-request-id' },
      anthropic: { platform: 'Anthropic', header: 'request-id' },
      gemini: { platform: 'Gemini', header: 'x-goog-request-id' },
      antigravity: { platform: 'Antigravity', header: 'x-goog-request-id' },
      grok: { platform: 'Grok', header: 'xai-request-id' },
    }

    const examples = computed<HeaderExample[]>(() => {
      const items: HeaderExample[] = []
      if (props.type === 'apikey') {
        items.push({
          label: 'sub2api',
          header: 'X-Client-Request-ID',
          note: t('admin.accounts.upstreamRequestIdHeaderHelp.sub2apiNote'),
        })
        items.push({ label: 'new-api / one-api', header: 'X-Oneapi-Request-Id' })
      }
      const official = props.platform ? OFFICIAL_REQUEST_ID_HEADERS[props.platform] : undefined
      if (official) {
        items.push({
          label: t('admin.accounts.upstreamRequestIdHeaderHelp.official', { platform: official.platform }),
          header: official.header,
        })
      }
      return items
    })

    const $ = ui.bindings({ t, examples, model })
    return () => (
      <div>
        {
          <div className="flex items-center">
            {<label className="input-label">{ui.text($.t('admin.accounts.upstreamRequestIdHeader'))}</label>}
            {
              <HelpTooltip {...ui.props({ widthClass: 'w-80' })}>
                {<p>{ui.text($.t('admin.accounts.upstreamRequestIdHeaderHelp.intro'))}</p>}
                {$.examples.length ? (
                  <>
                    {
                      <p className="mt-2 font-medium">
                        {ui.text($.t('admin.accounts.upstreamRequestIdHeaderHelp.examplesTitle'))}
                      </p>
                    }
                    {
                      <ul className="mt-1 space-y-1.5">
                        {ui.list($.examples, (item) => (
                          <li key={item.label}>
                            {
                              <div className="flex items-center justify-between gap-3">
                                {<span className="text-gray-300">{ui.text(item.label)}</span>}
                                {
                                  <code className="select-all rounded bg-white/10 px-1.5 py-0.5 font-mono text-[11px] text-white">
                                    {ui.text(item.header)}
                                  </code>
                                }
                              </div>
                            }
                            {item.note ? <p className="mt-0.5 text-gray-400">{ui.text(item.note)}</p> : null}
                          </li>
                        ))}
                      </ul>
                    }
                  </>
                ) : null}
              </HelpTooltip>
            }
          </div>
        }
        {
          <LiquidInput
            {...ui.dom(
              {
                'data-testid': 'upstream-request-id-header',
                type: 'text',
                className: 'input',
                placeholder: $.t('admin.accounts.upstreamRequestIdHeaderPlaceholder'),
              },
              ui.control(
                'input',
                'text',
                $.model,
                ($next: any) => {
                  $.model = $next
                },
                [],
                undefined,
              ),
            )}
          />
        }
      </div>
    )
  },
)
