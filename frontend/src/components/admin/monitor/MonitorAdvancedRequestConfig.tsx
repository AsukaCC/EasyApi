import { LiquidButton, LiquidInput, LiquidTextarea } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { APIMode, BodyOverrideMode, Provider } from '@/api/admin/channelMonitor'
import {
  API_MODE_RESPONSES,
  DEFAULT_GROK_MODEL,
  PROVIDER_GROK,
  PROVIDER_OPENAI,
} from '@/constants/channelMonitor'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorAdvancedRequestConfig',
  ['provider', 'apiMode', 'extraHeaders', 'bodyOverrideMode', 'bodyOverride'],
  ['onUpdateExtraHeaders', 'onUpdateBodyOverrideMode', 'onUpdateBodyOverride'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      provider?: Provider
      apiMode?: APIMode
      extraHeaders: Record<string, string>
      bodyOverrideMode: BodyOverrideMode
      bodyOverride: Record<string, unknown> | null
    }>()

    const emit = ctx.events<{
      (e: 'update:extraHeaders', value: Record<string, string>): void
      (e: 'update:bodyOverrideMode', value: BodyOverrideMode): void
      (e: 'update:bodyOverride', value: Record<string, unknown> | null): void
    }>()

    const { t } = useI18n()

    // ---- Headers key-value rows ----
    interface HeaderRow {
      name: string
      value: string
    }

    const headerRows = ref<HeaderRow[]>(toRows(props.extraHeaders))
    const headersError = ref('')

    watch(
      () => props.extraHeaders,
      (v) => {
        // 外部重置时（切换平台 / 应用模板）同步行。
        // 同值不回写，避免每次 commit 都把行重排。
        if (!isSameHeaderMap(toMap(headerRows.value), v)) {
          headerRows.value = toRows(v)
        }
        headersError.value = ''
      },
    )

    function toRows(h: Record<string, string>): HeaderRow[] {
      const entries = Object.entries(h || {})
      if (entries.length === 0) return [{ name: '', value: '' }]
      return entries.map(([name, value]) => ({ name, value }))
    }

    function toMap(rows: HeaderRow[]): Record<string, string> {
      const out: Record<string, string> = {}
      for (const row of rows) {
        const name = row.name.trim()
        if (name === '') continue
        out[name] = row.value
      }
      return out
    }

    function isSameHeaderMap(a: Record<string, string>, b: Record<string, string>): boolean {
      const ak = Object.keys(a)
      const bk = Object.keys(b || {})
      if (ak.length !== bk.length) return false
      for (const k of ak) {
        if (a[k] !== b[k]) return false
      }
      return true
    }

    function commitHeaders() {
      // 空白 name + 空白 value 的行允许保留作为"占位新行"，不报错；
      // name 非空但 value 为空（或反之）都视为用户正在编辑，同样不报错。
      // 只在 name 里含冒号这种明显不合法时兜一下。
      for (const row of headerRows.value) {
        const name = row.name.trim()
        if (name === '') continue
        if (name.includes(':') || /\s/.test(name)) {
          headersError.value = t('admin.channelMonitor.advanced.headerNameInvalid', { name })
          return
        }
      }
      headersError.value = ''
      emit('update:extraHeaders', toMap(headerRows.value))
    }

    function addRow() {
      headerRows.value.push({ name: '', value: '' })
    }

    function removeRow(index: number) {
      headerRows.value.splice(index, 1)
      if (headerRows.value.length === 0) {
        headerRows.value.push({ name: '', value: '' })
      }
      commitHeaders()
    }

    // ---- Body mode + JSON ----
    const bodyText = ref(serializeBody(props.bodyOverride))
    const bodyError = ref('')

    watch(
      () => props.bodyOverride,
      (v) => {
        bodyText.value = serializeBody(v)
        bodyError.value = ''
      },
    )

    function commitBody() {
      if (props.bodyOverrideMode === 'off') {
        return
      }
      const trimmed = bodyText.value.trim()
      if (trimmed === '') {
        emit('update:bodyOverride', null)
        bodyError.value = ''
        return
      }
      try {
        const parsed = JSON.parse(trimmed)
        if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
          bodyError.value = t('admin.channelMonitor.advanced.bodyJsonObjectError')
          return
        }
        emit('update:bodyOverride', parsed as Record<string, unknown>)
        bodyError.value = ''
      } catch (e) {
        bodyError.value =
          t('admin.channelMonitor.advanced.bodyJsonError') +
          ': ' +
          (e instanceof Error ? e.message : String(e))
      }
    }

    function formatBody() {
      const trimmed = bodyText.value.trim()
      if (trimmed === '') return
      try {
        const parsed = JSON.parse(trimmed)
        bodyText.value = JSON.stringify(parsed, null, 2)
        bodyError.value = ''
        // 同步把校验过的对象提交，避免格式化后焦点未移走时父组件读到旧值
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
          emit('update:bodyOverride', parsed as Record<string, unknown>)
        }
      } catch (e) {
        bodyError.value =
          t('admin.channelMonitor.advanced.bodyJsonError') +
          ': ' +
          (e instanceof Error ? e.message : String(e))
      }
    }

    function serializeBody(body: Record<string, unknown> | null): string {
      if (!body || Object.keys(body).length === 0) return ''
      return JSON.stringify(body, null, 2)
    }

    function updateBodyMode(mode: BodyOverrideMode) {
      emit('update:bodyOverrideMode', mode)
      // 切换到 off 时清掉 body（提示用户）
      if (mode === 'off') {
        emit('update:bodyOverride', null)
      }
    }

    const bodyModeOptions = computed<{ value: BodyOverrideMode; label: string }[]>(() => [
      { value: 'off', label: t('admin.channelMonitor.advanced.bodyModeOff') },
      { value: 'merge', label: t('admin.channelMonitor.advanced.bodyModeMerge') },
      { value: 'replace', label: t('admin.channelMonitor.advanced.bodyModeReplace') },
    ])

    function bodyModeButtonClass(mode: BodyOverrideMode): string {
      const active = props.bodyOverrideMode === mode
      if (active) {
        return 'components-admin-monitor-monitor-advanced-request-config__state'
      }
      return 'components-admin-monitor-monitor-advanced-request-config__state-2'
    }

    const bodyModeHint = computed(() => {
      switch (props.bodyOverrideMode) {
        case 'merge':
          return t('admin.channelMonitor.advanced.bodyModeHintMerge')
        case 'replace':
          return t('admin.channelMonitor.advanced.bodyModeHintReplace')
        default:
          return t('admin.channelMonitor.advanced.bodyModeHintOff')
      }
    })

    const bodyPlaceholder = computed(() => {
      if (props.provider === PROVIDER_OPENAI && props.apiMode === API_MODE_RESPONSES) {
        if (props.bodyOverrideMode === 'merge') {
          return '{\n  "max_output_tokens": 20\n}'
        }
        return '{\n  "model": "gpt-4o-mini",\n  "instructions": "You are a health check endpoint. Reply briefly.",\n  "input": "Reply with exactly: ok",\n  "max_output_tokens": 20,\n  "stream": false\n}'
      }
      if (props.provider === PROVIDER_OPENAI || props.provider === PROVIDER_GROK) {
        if (props.bodyOverrideMode === 'merge') {
          return '{\n  "max_tokens": 20\n}'
        }
        const model = props.provider === PROVIDER_GROK ? DEFAULT_GROK_MODEL : 'gpt-4o-mini'
        return `{\n  "model": "${model}",\n  "messages": [{"role":"user","content":"Reply with exactly: ok"}],\n  "max_tokens": 20,\n  "stream": false\n}`
      }
      if (props.bodyOverrideMode === 'merge') {
        return '{\n  "system": "You are Claude Code..."\n}'
      }
      return '{\n  "model": "claude-x",\n  "messages": [{"role":"user","content":"hi"}],\n  "max_tokens": 10\n}'
    })

    const $ = ui.bindings({
      t,
      headerRows,
      commitHeaders,
      removeRow,
      addRow,
      headersError,
      bodyModeOptions,
      bodyModeButtonClass,
      updateBodyMode,
      bodyModeHint,
      bodyText,
      formatBody,
      bodyPlaceholder,
      commitBody,
      bodyError,
    })
    return () => (
      <div className="components-admin-monitor-monitor-advanced-request-config__panel">
        {
          <div>
            {<label className="input-label">{ui.text($.t('admin.channelMonitor.advanced.headers'))}</label>}
            {
              <div className="components-admin-monitor-monitor-advanced-request-config__panel-2">
                {ui.list($.headerRows, (row, i) => (
                  <div key={i} className="components-admin-monitor-monitor-advanced-request-config__panel-3">
                    {
                      <LiquidInput
                        {...ui.dom(
                          {
                            type: 'text',
                            spellCheck: 'false',
                            placeholder: $.t('admin.channelMonitor.advanced.headerNamePlaceholder'),
                            className:
                              'components-admin-monitor-monitor-advanced-request-config__field input',
                            onBlur: $.commitHeaders,
                          },
                          ui.control(
                            'input',
                            'text',
                            row.name,
                            ($next: any) => {
                              row.name = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <LiquidInput
                        {...ui.dom(
                          {
                            type: 'text',
                            spellCheck: 'false',
                            placeholder: $.t('admin.channelMonitor.advanced.headerValuePlaceholder'),
                            className:
                              'components-admin-monitor-monitor-advanced-request-config__field-2 input',
                            onBlur: $.commitHeaders,
                          },
                          ui.control(
                            'input',
                            'text',
                            row.value,
                            ($next: any) => {
                              row.value = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          className: 'components-admin-monitor-monitor-advanced-request-config__action',
                          title: $.t('common.delete'),
                          onClick: () => {
                            $.removeRow(i)
                          },
                        })}
                      >
                        {
                          <svg
                            className="components-admin-monitor-monitor-advanced-request-config__icon"
                            fill="none"
                            stroke="currentColor"
                            viewBox="0 0 24 24"
                          >
                            {
                              <path
                                {...ui.dom({
                                  strokeLinecap: 'round',
                                  strokeLinejoin: 'round',
                                  strokeWidth: '2',
                                  d: 'M6 18L18 6M6 6l12 12',
                                })}
                              />
                            }
                          </svg>
                        }
                      </LiquidButton>
                    }
                  </div>
                ))}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-admin-monitor-monitor-advanced-request-config__action-2',
                      onClick: $.addRow,
                    })}
                  >
                    {
                      <svg
                        className="components-admin-monitor-monitor-advanced-request-config__icon-2"
                        fill="none"
                        stroke="currentColor"
                        viewBox="0 0 24 24"
                      >
                        {
                          <path
                            {...ui.dom({
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M12 4v16m8-8H4',
                            })}
                          />
                        }
                      </svg>
                    }{' '}
                    {ui.text($.t('admin.channelMonitor.advanced.headerAddRow'))}
                  </LiquidButton>
                }
              </div>
            }
            {$.headersError ? (
              <p className="components-admin-monitor-monitor-advanced-request-config__description">
                {ui.text($.headersError)}
              </p>
            ) : (
              <p className="components-admin-monitor-monitor-advanced-request-config__description-2">
                {ui.text($.t('admin.channelMonitor.advanced.headersHint'))}
              </p>
            )}
          </div>
        }
        {
          <div>
            {<label className="input-label">{ui.text($.t('admin.channelMonitor.advanced.bodyMode'))}</label>}
            {
              <div className="components-admin-monitor-monitor-advanced-request-config__panel-4">
                {ui.list($.bodyModeOptions, (opt) => (
                  <LiquidButton
                    key={opt.value}
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: [
                        'components-admin-monitor-monitor-advanced-request-config__action-3',
                        $.bodyModeButtonClass(opt.value),
                      ],
                      onClick: () => {
                        $.updateBodyMode(opt.value)
                      },
                    })}
                  >
                    {ui.text(opt.label)}
                  </LiquidButton>
                ))}
              </div>
            }
            {
              <p className="components-admin-monitor-monitor-advanced-request-config__description-2">
                {ui.text($.bodyModeHint)}
              </p>
            }
          </div>
        }
        {ctx.props.bodyOverrideMode !== 'off' ? (
          <div>
            {
              <div className="components-admin-monitor-monitor-advanced-request-config__panel-5">
                {
                  <label className="components-admin-monitor-monitor-advanced-request-config__label input-label">
                    {ui.text($.t('admin.channelMonitor.advanced.bodyJson'))}
                  </label>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-admin-monitor-monitor-advanced-request-config__action-4',
                      disabled: !$.bodyText.trim(),
                      onClick: $.formatBody,
                    })}
                  >
                    {ui.text($.t('admin.channelMonitor.advanced.bodyJsonFormat'))}
                  </LiquidButton>
                }
              </div>
            }
            {
              <LiquidTextarea
                {...ui.dom(
                  {
                    rows: '10',
                    placeholder: $.bodyPlaceholder,
                    className: 'components-admin-monitor-monitor-advanced-request-config__field-3 input',
                    style: 'white-space: pre; overflow-wrap: normal; overflow-x: auto;',
                    spellCheck: 'false',
                    onBlur: $.commitBody,
                  },
                  ui.control(
                    'textarea',
                    '',
                    $.bodyText,
                    ($next: any) => {
                      $.bodyText = $next
                    },
                    [],
                    undefined,
                  ),
                )}
              />
            }
            {$.bodyError ? (
              <p className="components-admin-monitor-monitor-advanced-request-config__description">
                {ui.text($.bodyError)}
              </p>
            ) : (
              <p className="components-admin-monitor-monitor-advanced-request-config__description-2">
                {ui.text($.t('admin.channelMonitor.advanced.bodyJsonHint'))}
              </p>
            )}
          </div>
        ) : null}
      </div>
    )
  },
)
