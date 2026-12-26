import Icon from '@/components/icons/Icon'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import { adminAPI } from '@/api/admin'
import { useAppStore } from '@/stores/app'
import type { AccountConfigFile, AdminDataImportResult, AdminDataPayload } from '@/types'

import * as ui from '@/ui/view'

const MAX_IMPORT_BYTES = 8 * 1024 * 1024

// Server errors and proxy references can contain private data. Only render
// known messages and numeric row positions, including for older bundles.
function importIssue(message: string) {
  if (message === 'Invalid portable account settings') return 'dataImportInvalidConfig'
  if (message.startsWith('matching credentials already imported')) return 'dataImportDuplicate'
  if (message === 'proxy_key not found or ambiguous') return 'dataImportInvalidProxy'
  return 'dataImportInvalidEntry'
}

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
  const legacyImport = ref(false)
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

  const errorItems = computed(() => result.value?.errors || [])

  watch(
    () => props.show,
    (open) => {
      if (!open) {
        files.value = []
        legacyImport.value = false
        requiredKey = undefined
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
    if (!incoming.length) return
    files.value = []
    legacyImport.value = false
    result.value = null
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
    // Exports are pretty-printed. Bound raw files before parsing, then enforce
    // the exact API limit on the merged, compact request.
    if (picked.reduce((total, file) => total + file.size, 0) > MAX_IMPORT_BYTES * 4) {
      appStore.showError(t('admin.accounts.dataImportTooLarge'))
      return
    }
    files.value = picked
    selectionTime = new Date().toISOString()
    requiredKey = undefined
  }

  const handleDragEnter = () => {
    if (importing.value) return
    dragDepth.value += 1
  }

  const handleDragLeave = () => {
    dragDepth.value = Math.max(0, dragDepth.value - 1)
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

  const isConfigFile = (value: unknown): value is AccountConfigFile => {
    if (!value || typeof value !== 'object') return false
    const file = value as Record<string, unknown>
    return file.type === 'easyapi-account-config' && file.version === 1 &&
      Array.isArray(file.accounts) && file.accounts.length > 0 &&
      Object.keys(file).every((key) => ['type', 'version', 'accounts', 'skipped_shadows'].includes(key))
  }

  const submitSelection = async (data: AccountConfigFile | AdminDataPayload) => {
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
      const configs: AccountConfigFile[] = []
      const dataPayloads: AdminDataPayload[] = []
      for (const sourceFile of files.value) {
        let parsed: unknown
        try {
          parsed = JSON.parse(await readFileAsText(sourceFile))
        } catch {
          appStore.showError(t('admin.accounts.dataImportParseFailedFile', { name: sourceFile.name }))
          return
        }
        if (isConfigFile(parsed)) {
          configs.push(parsed)
          continue
        }
        if (!isValidDataPayload(parsed)) {
          appStore.showError(t('admin.accounts.dataImportInvalidFile', { name: sourceFile.name }))
          return
        }
        dataPayloads.push(parsed)
      }
      if (configs.length && dataPayloads.length) {
        appStore.showError(t('admin.accounts.dataImportMixed'))
        return
      }
      if (dataPayloads.length && !legacyImport.value) {
        legacyImport.value = true
        return
      }
      const dataPayload: AdminDataPayload | AccountConfigFile = configs.length
        ? { type: 'easyapi-account-config', version: 1, accounts: configs.flatMap((file) => file.accounts) }
        : mergeDataPayloads(dataPayloads)
      const bytes = new Blob([JSON.stringify({ data: dataPayload, skip_default_group_bind: true })]).size
      if (bytes > MAX_IMPORT_BYTES) {
        appStore.showError(t('admin.accounts.dataImportTooLarge'))
        return
      }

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
        appStore.showError(t(legacyImport.value ? 'admin.accounts.dataImportCompletedWithErrors' : 'admin.accounts.dataImportAccountErrors', msgParams))
      } else {
        appStore.showSuccess(t('admin.accounts.dataImportSuccess', msgParams))
        emit('imported')
      }
    } catch {
      appStore.showError(t('admin.accounts.dataImportFailed'))
    } finally {
      importing.value = false
    }
  }

  return () => (
    <BaseDialog
      show={props.show}
      title={t('admin.accounts.dataImportTitle')}
      closeOnClickOutside={!importing.value}
      showCloseButton={!importing.value}
      onClose={handleClose}
      slots={{
        footer: () => (
          <div className="flex flex-wrap justify-end gap-2">
            <LiquidButton type="button" variant="outline" disabled={importing.value} onClick={handleClose}>
              {t(result.value ? 'common.close' : 'common.cancel')}
            </LiquidButton>
            <LiquidButton type="submit" form="import-data-form" disabled={!files.value.length || importing.value || !!result.value}>
              {t(importing.value ? 'admin.accounts.dataImporting' : legacyImport.value ? 'admin.accounts.dataImportConfirmBackup' : 'admin.accounts.dataImportButton')}
            </LiquidButton>
          </div>
        ),
      }}
    >
      <form id="import-data-form" className="grid min-w-0 gap-3 text-sm"
        onSubmit={(event) => { event.preventDefault(); void handleImport() }}>
        <LiquidInput type="file" accept=".json,application/json" multiple hidden className="hidden"
          aria-label={t('admin.accounts.dataImportFile')} ref={ctx.attach('fileInput', fileInput)}
          onChange={(event) => {
            setSelectedFiles(event.currentTarget.files)
            event.currentTarget.value = ''
          }} />
        <LiquidButton type="button" variant="outline" disabled={importing.value}
          className={'h-auto min-h-28 w-full min-w-0 flex-col gap-2 whitespace-normal border-dashed px-4 py-5 ' +
            (dragActive.value ? 'border-primary bg-primary/10' : '')}
          onClick={openFilePicker}
          onDragOver={(event) => event.preventDefault()}
          onDragEnter={handleDragEnter}
          onDragLeave={handleDragLeave}
          onDrop={(event) => {
            event.preventDefault()
            dragDepth.value = 0
            setSelectedFiles(event.dataTransfer.files)
          }}>
          <Icon name="upload" size="md" className="text-primary" />
          <span className="max-w-full break-all">{selectedFilesLabel.value || t('admin.accounts.dataImportHint')}</span>
        </LiquidButton>
        {legacyImport.value
          ? <p role="alert" className="rounded-md bg-muted p-3 text-sm font-medium">{t('admin.accounts.dataImportLegacyWarning')}</p>
          : <p className="text-xs leading-relaxed text-muted-foreground">{t('admin.accounts.dataImportWarning')}</p>}
        {result.value && (
          <div role="status" className="grid gap-2 rounded-lg border bg-muted/40 p-3 text-xs">
            <p className="font-medium">{t(legacyImport.value ? 'admin.accounts.dataImportResultSummary' : 'admin.accounts.dataImportAccountSummary', {
              account_created: result.value.account_created, account_failed: result.value.account_failed,
              proxy_created: result.value.proxy_created, proxy_reused: result.value.proxy_reused,
              proxy_failed: result.value.proxy_failed,
            })}</p>
            {!!errorItems.value.length && (
              <ul className="max-h-40 space-y-1 overflow-y-auto text-destructive">
                {errorItems.value.map((item, index) => (
                  <li key={index}>
                    {t(item.kind === 'proxy' ? 'admin.accounts.dataImportProxy' : 'admin.accounts.dataImportAccount')}
                    {item.name && /^#\d+$/.test(item.name) ? ' ' + item.name : ''} · {t('admin.accounts.' + importIssue(item.message))}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </form>
    </BaseDialog>
  )
})
