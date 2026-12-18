import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { GROK_BASE_URL_PRESETS, type GrokBaseUrlPreset } from './credentialsBuilder'
import './GrokBaseUrlPresets.css'

import * as ui from '@/ui/view'

export default ui.view('GrokBaseUrlPresets', [], ['onSelect'], [], (ctx) => {
  // Grok 快捷端点：点击把预设地址填入调用方的输入框。
  // 仅是快速填充，不限制可填值——输入框仍接受任意第三方转发地址。
  const emit = ctx.events<{
    (e: 'select', url: string): void
  }>()

  const { t } = useI18n()

  const presetLabel = (preset: GrokBaseUrlPreset) =>
    preset.label ?? t(`admin.accounts.grokCustomBaseUrl.presets.${preset.labelKey}`)

  const displayUrl = (url: string) => url.replace(/^https?:\/\//i, '')

  const $ = ui.bindings({ GROK_BASE_URL_PRESETS, emit, presetLabel, displayUrl })
  return () => (
    <div data-s-227c7df67="" className="grok-base-url-presets">
      {ui.list($.GROK_BASE_URL_PRESETS, (preset) => (
        <LiquidButton
          key={preset.url}
          {...ui.props({
            'data-s-227c7df67': '',
            variant: 'ghost',
            type: 'button',
            'data-testid': 'grok-base-url-preset',
            className: 'grok-base-url-presets__option',
            onClick: () => {
              $.emit('select', preset.url)
            },
          })}
        >
          {ui.text($.presetLabel(preset))}
          {' ('}
          {ui.text($.displayUrl(preset.url))}
          {') '}
        </LiquidButton>
      ))}
    </div>
  )
})
