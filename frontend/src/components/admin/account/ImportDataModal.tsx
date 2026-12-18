import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import { adminAPI } from '@/api/admin'
import { useAppStore } from '@/stores/app'
import type { AdminDataImportResult, AdminDataPayload } from '@/types'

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
  const files = ref<File[]>([])
  let selectionTime = ''
  let requiredKey: string | undefined
  const dragDepth = ref(0)
  const dragActive = computed(() => dragDepth.value > 0)
  const hasCreatedData = ref(false)
  const result = ref<AdminDataImportResult | null>(null)

  const fileInput = ref<HTMLInputElement | null>(null)
  const selectedFilesLabel = computed(() => {
    if (files.value.length === 0) return ''
    if (files.value.length === 1) return files.value[0]?.name || ''
    return t('admin.accounts.selectedCount', { count: files.value.length })
  })
  const fileListTitle = computed(() => files.value.map((item) => item.name).join(', '))

  const errorItems = computed(() => result.value?.errors || [])

  watch(
    () => props.show,
    (open) => {
      if (open) {
        files.value = []
        dragDepth.value = 0
        hasCreatedData.value = false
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
    setSelectedFiles(target.files)
    target.value = ''
  }

  const handleClose = () => {
    if (importing.value) return
    if (hasCreatedData.value) {
      hasCreatedData.value = false
      emit('imported')
    }
    emit('close')
  }

  const isJsonFile = (sourceFile: File) => {
    const name = sourceFile.name.toLowerCase()
    return name.endsWith('.json') || sourceFile.type === 'application/json'
  }

  const setSelectedFiles = (sourceFiles: FileList | File[] | null | undefined) => {
    if (importing.value) return
    const incoming = Array.from(sourceFiles || [])
    const picked = incoming.filter(isJsonFile)
    if (!picked.length) {
      appStore.showError(t('admin.accounts.dataImportSelectFile'))
      return
    }
    if (picked.length < incoming.length) {
      appStore.showWarning(
        t('admin.accounts.dataImportIgnoredFiles', { count: incoming.length - picked.length }),
      )
    }
    files.value = picked
    selectionTime = new Date().toISOString()
    requiredKey = undefined
    result.value = null
  }

  const handleDragEnter = () => {
    if (importing.value) return
    dragDepth.value += 1
  }

  const handleDragLeave = () => {
    dragDepth.value = Math.max(0, dragDepth.value - 1)
  }

  const handleDrop = (event: DragEvent) => {
    dragDepth.value = 0
    if (importing.value) return
    setSelectedFiles(event.dataTransfer?.files)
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
      reader.onerror = () => reject(reader.error || new Error('Failed to read file'))
      reader.readAsText(sourceFile)
    })
  }

  const SUPPORTED_DATA_TYPES = ['easysub2api-data', 'sub2api-data', 'sub2api-bundle']
  const SUPPORTED_DATA_VERSION = 1

  // 与后端 validateDataHeader 对齐:合并前逐文件校验,避免坏文件混入合并 payload 后
  // 报错无法定位来源,或绕过后端本会对单文件做的 type/version 检查。
  const isValidDataPayload = (payload: unknown): payload is AdminDataPayload => {
    if (!payload || typeof payload !== 'object' || Array.isArray(payload)) return false
    const candidate = payload as Record<string, unknown>
    if (
      candidate.type !== undefined &&
      candidate.type !== '' &&
      !SUPPORTED_DATA_TYPES.includes(candidate.type as string)
    ) {
      return false
    }
    if (
      candidate.version !== undefined &&
      candidate.version !== 0 &&
      candidate.version !== SUPPORTED_DATA_VERSION
    ) {
      return false
    }
    return Array.isArray(candidate.proxies) && Array.isArray(candidate.accounts)
  }

  const mergeDataPayloads = (payloads: AdminDataPayload[]): AdminDataPayload => {
    const [firstPayload] = payloads
    if (payloads.length === 1 && firstPayload) return firstPayload

    return {
      type: payloads.find((item) => typeof item.type === 'string')?.type,
      version: payloads.find((item) => typeof item.version === 'number')?.version,
      exported_at: selectionTime,
      proxies: payloads.flatMap((item) => item.proxies),
      accounts: payloads.flatMap((item) => item.accounts),
      skipped_shadows: payloads.reduce((sum, item) => {
        const count = Number(item.skipped_shadows || 0)
        return Number.isFinite(count) ? sum + count : sum
      }, 0),
    }
  }

  const submitSelection = async (data: AdminDataPayload) => {
    const payload = { data, skip_default_group_bind: true }
    if (requiredKey) return adminAPI.accounts.importData(payload, requiredKey)
    try {
      return await adminAPI.accounts.importData(payload)
    } catch (error) {
      if (
        !error ||
        typeof error !== 'object' ||
        !('reason' in error) ||
        error.reason !== 'IDEMPOTENCY_KEY_REQUIRED'
      )
        throw error
      // The server rejected the unkeyed request before writing. Keep only a random
      // identifier in memory so retries of this selection can reuse the receipt.
      const nonce = crypto.getRandomValues(new Uint32Array(4))
      requiredKey = 'account-import-' + Array.from(nonce, (n) => n.toString(16).padStart(8, '0')).join('')
      return adminAPI.accounts.importData(payload, requiredKey)
    }
  }

  const handleImport = async () => {
    if (importing.value) return
    if (files.value.length === 0) {
      appStore.showError(t('admin.accounts.dataImportSelectFile'))
      return
    }

    importing.value = true
    try {
      const dataPayloads: AdminDataPayload[] = []
      for (const sourceFile of files.value) {
        let parsed: unknown
        try {
          parsed = JSON.parse(await readFileAsText(sourceFile))
        } catch {
          appStore.showError(t('admin.accounts.dataImportParseFailedFile', { name: sourceFile.name }))
          return
        }
        if (!isValidDataPayload(parsed)) {
          appStore.showError(t('admin.accounts.dataImportInvalidFile', { name: sourceFile.name }))
          return
        }
        dataPayloads.push(parsed)
      }
      const dataPayload = mergeDataPayloads(dataPayloads)

      const res = await submitSelection(dataPayload)

      result.value = res

      const msgParams: Record<string, unknown> = {
        account_created: res.account_created,
        account_failed: res.account_failed,
        proxy_created: res.proxy_created,
        proxy_reused: res.proxy_reused,
        proxy_failed: res.proxy_failed,
      }
      if (res.account_failed > 0 || res.proxy_failed > 0) {
        // 部分成功也创建了数据;弹窗关闭时通过 imported 通知父组件刷新列表
        if (res.account_created > 0 || res.proxy_created > 0) {
          hasCreatedData.value = true
        }
        appStore.showError(t('admin.accounts.dataImportCompletedWithErrors', msgParams))
      } else {
        appStore.showSuccess(t('admin.accounts.dataImportSuccess', msgParams))
        emit('imported')
      }
    } catch (error: any) {
      appStore.showError(error?.message || t('admin.accounts.dataImportFailed'))
    } finally {
      importing.value = false
    }
  }

  const $ = ui.bindings({
    t,
    handleClose,
    importing,
    handleImport,
    dragActive,
    handleDragEnter,
    handleDragLeave,
    handleDrop,
    fileListTitle,
    selectedFilesLabel,
    files,
    openFilePicker,
    handleFileChange,
    result,
    errorItems,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.accounts.dataImportTitle'),
        width: 'normal',
        closeOnClickOutside: true,
        onClose: $.handleClose,
        slots: {
          footer: () => (
            <div className="components-admin-account-import-data-modal__panel-14">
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
                    form: 'import-data-form',
                    disabled: $.importing,
                  })}
                >
                  {ui.text(
                    $.importing
                      ? $.t('admin.accounts.dataImporting')
                      : $.t('admin.accounts.dataImportButton'),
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
            id: 'import-data-form',
            className: 'components-admin-account-import-data-modal__form',
            onSubmit: ui.event(['prevent'], $.handleImport),
          })}
        >
          {
            <div className="components-admin-account-import-data-modal__panel">
              {ui.text($.t('admin.accounts.dataImportHint'))}
            </div>
          }
          {
            <div className="components-admin-account-import-data-modal__panel-2">
              {ui.text($.t('admin.accounts.dataImportWarning'))}
            </div>
          }
          {
            <div>
              {<label className="input-label">{ui.text($.t('admin.accounts.dataImportFile'))}</label>}
              {
                <div
                  {...ui.dom({
                    className: [
                      'components-admin-account-import-data-modal__panel-3',
                      $.dragActive
                        ? 'components-admin-account-import-data-modal__panel-15'
                        : 'components-admin-account-import-data-modal__panel-16',
                    ],
                    onDragEnter: ui.event(['prevent'], $.handleDragEnter),
                    onDragOver: ui.event(['prevent'], () => {}),
                    onDragLeave: ui.event(['prevent'], $.handleDragLeave),
                    onDrop: ui.event(['prevent'], $.handleDrop),
                  })}
                >
                  {
                    <div className="components-admin-account-import-data-modal__panel-4">
                      {
                        <div
                          {...ui.dom({
                            className: 'components-admin-account-import-data-modal__panel-5',
                            title: $.fileListTitle,
                          })}
                        >
                          {ui.text($.selectedFilesLabel || $.t('admin.accounts.dataImportSelectFile'))}
                        </div>
                      }
                      {
                        <div className="components-admin-account-import-data-modal__panel-6">
                          {' JSON (.json) '}
                          {$.files.length > 1 ? (
                            <span>
                              {' · '}
                              {ui.text($.fileListTitle)}
                            </span>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        type: 'button',
                        className: 'components-admin-account-import-data-modal__action btn btn-secondary',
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
                    className: 'components-admin-account-import-data-modal__field',
                    accept: 'application/json,.json',
                    multiple: true,
                    onNativeChange: $.handleFileChange,
                  })}
                />
              }
            </div>
          }
          {$.result ? (
            <div className="components-admin-account-import-data-modal__panel-7">
              {
                <div className="components-admin-account-import-data-modal__panel-8">
                  {ui.text($.t('admin.accounts.dataImportResult'))}
                </div>
              }
              {
                <div className="components-admin-account-import-data-modal__panel-9">
                  {ui.text($.t('admin.accounts.dataImportResultSummary', $.result))}
                </div>
              }
              {$.errorItems.length ? (
                <div className="components-admin-account-import-data-modal__panel-10">
                  {
                    <div className="components-admin-account-import-data-modal__panel-11">
                      {ui.text($.t('admin.accounts.dataImportErrors'))}
                    </div>
                  }
                  {
                    <div className="components-admin-account-import-data-modal__panel-12">
                      {ui.list($.errorItems, (item, idx) => (
                        <div key={idx} className="components-admin-account-import-data-modal__panel-13">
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
