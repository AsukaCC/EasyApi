import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import { adminAPI } from '@/api/admin'
import { useAppStore } from '@/stores/app'
import type { AdminDataImportResult } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('ImportDataModal', ['show'], ['onClose', 'onImported'], ['show'], (ctx) => {
  interface Props {
    show: boolean
  }

  interface Emits {
    (e: 'close'): void
    (e: 'imported'): void
  }

  const props = ctx.inputs<Props>()
  const emit = ctx.events<Emits>()

  const { t } = useI18n()
  const appStore = useAppStore()

  const importing = ref(false)
  const hasImportedData = ref(false)
  const file = ref<File | null>(null)
  const result = ref<AdminDataImportResult | null>(null)

  const fileInput = ref<HTMLInputElement | null>(null)
  const fileName = computed(() => file.value?.name || '')

  const errorItems = computed(() => result.value?.errors || [])

  watch(
    () => props.show,
    (open) => {
      if (open) {
        file.value = null
        hasImportedData.value = false
        result.value = null
        if (fileInput.value) {
          fileInput.value.value = ''
        }
      }
    },
  )

  const openFilePicker = () => {
    fileInput.value?.click()
  }

  const handleFileChange = (event: Event) => {
    const target = event.target as HTMLInputElement
    file.value = target.files?.[0] || null
  }

  const handleClose = () => {
    if (importing.value) return
    if (hasImportedData.value) {
      hasImportedData.value = false
      emit('imported')
    }
    emit('close')
  }

  const readFileAsText = async (sourceFile: File): Promise<string> => {
    if (typeof sourceFile.text === 'function') {
      return sourceFile.text()
    }

    if (typeof sourceFile.arrayBuffer === 'function') {
      const buffer = await sourceFile.arrayBuffer()
      return new TextDecoder().decode(buffer)
    }

    return await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result ?? ''))
      reader.onerror = () => reject(reader.error || new Error(t('common.fileReadFailed')))
      reader.readAsText(sourceFile)
    })
  }

  const handleImport = async () => {
    if (!file.value) {
      appStore.showError(t('admin.proxies.dataImportSelectFile'))
      return
    }

    importing.value = true
    try {
      const text = await readFileAsText(file.value)
      const dataPayload = JSON.parse(text)

      const res = await adminAPI.proxies.importData({ data: dataPayload })

      result.value = res

      const msgParams: Record<string, unknown> = {
        proxy_created: res.proxy_created,
        proxy_reused: res.proxy_reused,
        proxy_failed: res.proxy_failed,
      }

      if (res.proxy_failed > 0) {
        hasImportedData.value ||= res.proxy_created > 0 || res.proxy_reused > 0
        appStore.showError(t('admin.proxies.dataImportCompletedWithErrors', msgParams))
      } else {
        hasImportedData.value = false
        appStore.showSuccess(t('admin.proxies.dataImportSuccess', msgParams))
        emit('imported')
      }
    } catch (error: any) {
      if (error instanceof SyntaxError) {
        appStore.showError(t('admin.proxies.dataImportParseFailed'))
      } else {
        appStore.showError(error?.message || t('admin.proxies.dataImportFailed'))
      }
    } finally {
      importing.value = false
    }
  }

  const $ = ui.bindings({
    t,
    handleClose,
    importing,
    handleImport,
    fileName,
    openFilePicker,
    handleFileChange,
    result,
    errorItems,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.proxies.dataImportTitle'),
        width: 'normal',
        closeOnClickOutside: true,
        onClose: $.handleClose,
        slots: {
          footer: () => (
            <div className="components-admin-proxy-import-data-modal__panel-14">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    className: 'btn btn-secondary',
                    type: 'button',
                    disabled: $.importing,
                    onClick: $.handleClose,
                  })}
                >
                  {ui.text($.t('common.cancel'))}
                </LiquidButton>
              }
              {
                <button
                  {...ui.dom({
                    className: 'btn btn-primary',
                    type: 'submit',
                    form: 'import-proxy-data-form',
                    disabled: $.importing,
                  })}
                >
                  {ui.text(
                    $.importing ? $.t('admin.proxies.dataImporting') : $.t('admin.proxies.dataImportButton'),
                  )}
                </button>
              }
            </div>
          ),
        },
      })}
    >
      {
        <form
          {...ui.dom({
            id: 'import-proxy-data-form',
            className: 'components-admin-proxy-import-data-modal__form',
            onSubmit: ui.event(['prevent'], $.handleImport),
          })}
        >
          {
            <div className="components-admin-proxy-import-data-modal__panel">
              {ui.text($.t('admin.proxies.dataImportHint'))}
            </div>
          }
          {
            <div className="components-admin-proxy-import-data-modal__panel-2">
              {ui.text($.t('admin.proxies.dataImportWarning'))}
            </div>
          }
          {
            <div>
              {<label className="input-label">{ui.text($.t('admin.proxies.dataImportFile'))}</label>}
              {
                <div className="components-admin-proxy-import-data-modal__panel-3">
                  {
                    <div className="components-admin-proxy-import-data-modal__panel-4">
                      {
                        <div className="components-admin-proxy-import-data-modal__panel-5">
                          {ui.text($.fileName || $.t('admin.proxies.dataImportSelectFile'))}
                        </div>
                      }
                      {
                        <div className="components-admin-proxy-import-data-modal__panel-6">
                          {'JSON (.json)'}
                        </div>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'components-admin-proxy-import-data-modal__action btn btn-secondary',
                        onClick: $.openFilePicker,
                      })}
                    >
                      {ui.text($.t('common.chooseFile'))}
                    </LiquidButton>
                  }
                </div>
              }
              {
                <input
                  {...ui.dom({
                    ref: ctx.attach('fileInput', fileInput),
                    type: 'file',
                    className: 'components-admin-proxy-import-data-modal__field',
                    accept: 'application/json,.json',
                    onNativeChange: $.handleFileChange,
                  })}
                />
              }
            </div>
          }
          {$.result ? (
            <div className="components-admin-proxy-import-data-modal__panel-7">
              {
                <div className="components-admin-proxy-import-data-modal__panel-8">
                  {ui.text($.t('admin.proxies.dataImportResult'))}
                </div>
              }
              {
                <div className="components-admin-proxy-import-data-modal__panel-9">
                  {ui.text($.t('admin.proxies.dataImportResultSummary', $.result))}
                </div>
              }
              {$.errorItems.length ? (
                <div className="components-admin-proxy-import-data-modal__panel-10">
                  {
                    <div className="components-admin-proxy-import-data-modal__panel-11">
                      {ui.text($.t('admin.proxies.dataImportErrors'))}
                    </div>
                  }
                  {
                    <div className="components-admin-proxy-import-data-modal__panel-12">
                      {ui.list($.errorItems, (item, idx) => (
                        <div key={idx} className="components-admin-proxy-import-data-modal__panel-13">
                          {ui.text(item.kind)} {ui.text(item.name || item.proxy_key || '-')}
                          {' — '}
                          {ui.text(item.message)}
                        </div>
                      ))}
                    </div>
                  }
                </div>
              ) : null}
            </div>
          ) : null}
        </form>
      }
    </BaseDialog>
  )
})
