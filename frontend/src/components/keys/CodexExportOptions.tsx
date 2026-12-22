import { LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { CodexExportSettings } from '@/utils/ccswitchImport'
import './CodexExportOptions.css'

import * as ui from '@/ui/view'

export default ui.view('CodexExportOptions', ['modelValue'], ['onUpdateModelValue'], [], (ctx) => {
  const props = ctx.inputs<{ modelValue: CodexExportSettings }>()
  const emit = ctx.events<{ 'update:modelValue': [value: CodexExportSettings] }>()
  const { t } = useI18n()
  function update<K extends keyof CodexExportSettings>(key: K, value: CodexExportSettings[K]) {
    emit('update:modelValue', { ...props.modelValue, [key]: value })
  }

  const $ = ui.bindings({ t, update })
  return () => (
    <div data-s-0c03af7a2="" className="codex-export-options">
      {
        <label data-s-0c03af7a2="" className="form-label">
          {ui.text($.t('keys.useKeyModal.codexOptions.model'))}{' '}
          {
            <LiquidInput
              {...ui.dom({
                'data-s-0c03af7a2': '',
                className: 'input',
                'data-testid': 'codex-main-model',
                value: ctx.props.modelValue.model,
                onInput: ($event: any) => {
                  $.update('model', ($event.target as HTMLInputElement).value)
                },
              })}
            />
          }
        </label>
      }
      {
        <label data-s-0c03af7a2="" className="codex-export-options__toggle">
          {
            <LiquidCheckboxField
              {...ui.props({
                'data-s-0c03af7a2': '',
                type: 'checkbox',
                'data-testid': 'codex-subagent-follow',
                checked: ctx.props.modelValue.subagentModel === null,
                onNativeChange: ($event: any) => {
                  $.update(
                    'subagentModel',
                    ($event.target as HTMLInputElement).checked ? null : ctx.props.modelValue.model,
                  )
                },
              })}
            />
          }{' '}
          {ui.text($.t('keys.useKeyModal.codexOptions.followMain'))}
        </label>
      }
      {ctx.props.modelValue.subagentModel !== null ? (
        <label data-s-0c03af7a2="" className="form-label">
          {ui.text($.t('keys.useKeyModal.codexOptions.subagent'))}{' '}
          {
            <LiquidInput
              {...ui.dom({
                'data-s-0c03af7a2': '',
                className: 'input',
                'data-testid': 'codex-subagent-model',
                value: ctx.props.modelValue.subagentModel,
                onInput: ($event: any) => {
                  $.update('subagentModel', ($event.target as HTMLInputElement).value)
                },
              })}
            />
          }
        </label>
      ) : null}
      {
        <label data-s-0c03af7a2="" className="codex-export-options__toggle">
          {
            <LiquidCheckboxField
              {...ui.props({
                'data-s-0c03af7a2': '',
                type: 'checkbox',
                'data-testid': 'codex-websocket',
                checked: ctx.props.modelValue.websocketEnabled,
                onNativeChange: ($event: any) => {
                  $.update('websocketEnabled', ($event.target as HTMLInputElement).checked)
                },
              })}
            />
          }{' '}
          {ui.text($.t('keys.useKeyModal.codexOptions.websocket'))}
        </label>
      }
    </div>
  )
})
