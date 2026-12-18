import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { CN_BASE_URL_PRESETS, type CnBaseUrlPreset } from './credentialsBuilder'
import './CnBaseUrlPresets.css'

import * as ui from '@/ui/view'

export default ui.view(
  'CnBaseUrlPresets',
  ['platform', 'mode', 'protocol', 'currentUrl'],
  ['onSelect'],
  [],
  (ctx) => {
    // 国产供应商快捷端点：点击把预设地址（及对应账号类型/协议）回填到调用方。
    // 与 Grok 预设一致，仅作快速填充，输入框仍接受任意第三方转发地址。
    // 传入 protocol 时只显示该协议档的预设（协议 × 账号类型正交分档）。
    const props = ctx.inputs<{
      platform: 'kimi' | 'zhipu' | 'deepseek' | 'minimax'
      /** 当前已选账号类型，用于过滤和高亮匹配的预设 */
      mode?: 'payg' | 'coding'
      /** 当前已选 API 协议，用于过滤和高亮匹配的预设 */
      protocol?: 'chat_completions' | 'anthropic' | 'responses'
      /** 当前输入框中的 base url，用于高亮完全匹配项 */
      currentUrl?: string
    }>()

    const emit = ctx.events<{
      (e: 'select', preset: CnBaseUrlPreset): void
    }>()

    const presets = computed(() => {
      const all = CN_BASE_URL_PRESETS[props.platform] ?? []
      // 只按协议过滤：同协议下 payg/coding 两档都展示，点击即同时切换账号类型。
      if (props.protocol == null) return all
      return all.filter((p) => p.protocol === props.protocol)
    })

    const isActive = (preset: CnBaseUrlPreset) =>
      (props.mode != null && preset.mode === props.mode) || preset.url === props.currentUrl

    const displayUrl = (url: string) => url.replace(/^https?:\/\//i, '')

    const $ = ui.bindings({ presets, isActive, emit, displayUrl })
    return () => (
      <div data-s-c55a307d5="" className="cn-base-url-presets">
        {ui.list($.presets, (preset) => (
          <LiquidButton
            key={preset.mode + ':' + preset.protocol + ':' + preset.url}
            {...ui.props({
              'data-s-c55a307d5': '',
              variant: 'ghost',
              type: 'button',
              'data-testid': 'cn-base-url-preset',
              className: [
                'cn-base-url-presets__option',
                $.isActive(preset)
                  ? 'cn-base-url-presets__option--active'
                  : 'cn-base-url-presets__option--idle',
              ],
              onClick: () => {
                $.emit('select', preset)
              },
            })}
          >
            {ui.text(preset.label)}
            {' ('}
            {ui.text($.displayUrl(preset.url))}
            {') '}
          </LiquidButton>
        ))}
      </div>
    )
  },
)
