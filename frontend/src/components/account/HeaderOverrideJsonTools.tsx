import { LiquidButton, LiquidTextarea } from '@/components/liquid'
import { computed, nextTick, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useClipboard } from '@/composables/useClipboard'
import {
  parseHeaderOverridesJson,
  serializeHeaderOverrideRows,
  type HeaderOverrideRow,
} from './credentialsBuilder'

import * as ui from '@/ui/view'

export default ui.view('HeaderOverrideJsonTools', ['rows'], ['onUpdateRows'], [], (ctx) => {
  const props = ctx.inputs<{
    rows: HeaderOverrideRow[]
  }>()

  const emit = ctx.events<{
    (e: 'update:rows', rows: HeaderOverrideRow[]): void
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard } = useClipboard()

  // JSON 示例语言中立，且花括号会被 旧版翻译 消息编译器当作插值占位符解析
  // 导致渲染时抛 SyntaxError，因此不走 i18n。
  const IMPORT_JSON_PLACEHOLDER = '{"user-agent": "my-client/1.0", "x-relay-token": "..."}'

  const showImportPanel = ref(false)
  const importText = ref('')
  const importPanelRef = ref<HTMLElement | null>(null)
  const importTextareaRef = ref<HTMLTextAreaElement | null>(null)

  const hasNamedRows = computed(() => props.rows.some((row) => row.name.trim()))

  // 面板在弹窗滚动容器（.modal-body）内向下展开，可能落在当前视野之外，
  // 打开后必须主动滚入视野，否则看起来像点击无效。
  const toggleImportPanel = async () => {
    showImportPanel.value = !showImportPanel.value
    if (!showImportPanel.value) return
    await nextTick()
    importPanelRef.value?.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
    importTextareaRef.value?.focus({ preventScroll: true })
  }

  const closeImportPanel = () => {
    showImportPanel.value = false
    importText.value = ''
  }

  const applyImport = () => {
    const rows = parseHeaderOverridesJson(importText.value)
    if (rows === null) {
      appStore.showError(t('admin.accounts.headerOverride.importJsonInvalid'))
      return
    }
    emit('update:rows', rows)
    closeImportPanel()
  }

  const copyAsJson = () => {
    void copyToClipboard(serializeHeaderOverrideRows(props.rows))
  }

  const $ = ui.bindings({
    toggleImportPanel,
    t,
    hasNamedRows,
    copyAsJson,
    IMPORT_JSON_PLACEHOLDER,
    importText,
    applyImport,
    closeImportPanel,
    showImportPanel,
  })
  return () => (
    <>
      {
        <LiquidButton
          {...ui.props({
            variant: 'ghost',
            type: 'button',
            className: 'components-account-header-override-json-tools__action',
            onClick: $.toggleImportPanel,
          })}
        >
          {ui.text($.t('admin.accounts.headerOverride.importJson'))}
        </LiquidButton>
      }
      {
        <LiquidButton
          {...ui.props({
            variant: 'ghost',
            type: 'button',
            className: 'components-account-header-override-json-tools__action-2',
            disabled: !$.hasNamedRows,
            onClick: $.copyAsJson,
          })}
        >
          {ui.text($.t('admin.accounts.headerOverride.copyJson'))}
        </LiquidButton>
      }
      {$.showImportPanel ? (
        <div
          {...ui.dom({
            ref: ctx.attach('importPanelRef', importPanelRef),
            className: 'components-account-header-override-json-tools__panel',
          })}
        >
          {
            <LiquidTextarea
              {...ui.dom(
                {
                  ref: ctx.attach('importTextareaRef', importTextareaRef),
                  rows: '5',
                  className: 'components-account-header-override-json-tools__field input',
                  placeholder: $.IMPORT_JSON_PLACEHOLDER,
                },
                ui.control(
                  'textarea',
                  '',
                  $.importText,
                  ($next: any) => {
                    $.importText = $next
                  },
                  [],
                  undefined,
                ),
              )}
            />
          }
          {
            <div className="components-account-header-override-json-tools__panel-2">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'components-account-header-override-json-tools__action-3',
                    onClick: $.applyImport,
                  })}
                >
                  {ui.text($.t('admin.accounts.headerOverride.importJsonApply'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'ghost',
                    type: 'button',
                    className: 'components-account-header-override-json-tools__action-4',
                    onClick: $.closeImportPanel,
                  })}
                >
                  {ui.text($.t('admin.accounts.headerOverride.importJsonCancel'))}
                </LiquidButton>
              }
            </div>
          }
          {
            <p className="components-account-header-override-json-tools__description">
              {ui.text($.t('admin.accounts.headerOverride.importJsonHint'))}
            </p>
          }
        </div>
      ) : null}
    </>
  )
})
