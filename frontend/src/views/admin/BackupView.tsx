import { LiquidButton, LiquidInput, LiquidCheckboxField, buttonVariants } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed, onBeforeUnmount, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api'
import { useAppStore } from '@/stores'
import type {
  BackupS3Config,
  BackupScheduleConfig,
  BackupMonthlyArchiveConfig,
  BackupRecord,
  BackupDownloadPart,
  ImageStorageConfig,
} from '@/api/admin/backup'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import BackupArchiveSettings from '@/components/admin/BackupArchiveSettings'
import './BackupView.css'

import * as ui from '@/ui/view'

export default ui.view('BackupView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const backupStepUp = useStepUp()

  // 敏感操作被 2FA 门控拦截时的统一提示。
  function reportStepUpBlocked(error: unknown): boolean {
    if (!isStepUpBlocked(error)) return false
    appStore.showError(
      stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
        ? t('stepUp.adminApiKeyForbidden')
        : t('stepUp.notEnabled'),
    )
    return true
  }

  // S3 config
  const s3Form = ref<BackupS3Config>({
    endpoint: '',
    region: 'auto',
    bucket: '',
    access_key_id: '',
    secret_access_key: '',
    prefix: 'backups/',
    force_path_style: false,
  })
  const s3SecretConfigured = ref(false)
  const savingS3 = ref(false)
  const testingS3 = ref(false)

  // Async image object storage. Shares the S3 client with backups, so the default is
  // to reuse the credentials configured above and only differ by prefix.
  const imageStorageForm = ref<ImageStorageConfig>({
    enabled: false,
    reuse_backup_s3: true,
    bucket: '',
    prefix: 'images/',
    public_base_url: '',
    presign_expiry_hours: 24,
    max_download_bytes: 33554432,
    endpoint: '',
    region: 'auto',
    access_key_id: '',
    secret_access_key: '',
    force_path_style: false,
  })
  const imageStorageSecretConfigured = ref(false)
  const savingImageStorage = ref(false)
  const testingImageStorage = ref(false)

  // Schedule config
  const scheduleForm = ref<BackupScheduleConfig>({
    enabled: false,
    cron_expr: '0 2 * * *',
    retain_days: 14,
    retain_count: 10,
  })
  const savingSchedule = ref(false)
  const archiveForm = ref<BackupMonthlyArchiveConfig>({
    enabled: false,
    days: [1],
    include_month_end: false,
    retain_count: 0,
  })
  // Disabling hides the archive parameters, so a save while disabled keeps the
  // persisted parameters and only turns the rule off.
  const savedArchive = ref<BackupMonthlyArchiveConfig>(cloneArchive(archiveForm.value))
  const archivePayload = computed<BackupMonthlyArchiveConfig>(() =>
    archiveForm.value.enabled
      ? cloneArchive(archiveForm.value)
      : { ...cloneArchive(savedArchive.value), enabled: false },
  )
  function cloneArchive(config: BackupMonthlyArchiveConfig): BackupMonthlyArchiveConfig {
    return { ...config, days: [...config.days] }
  }
  const scheduleValidationError = computed(() => {
    const counts = [scheduleForm.value.retain_days, scheduleForm.value.retain_count]
    if (archiveForm.value.enabled) counts.push(archiveForm.value.retain_count)
    if (!counts.every((value) => Number.isSafeInteger(value) && value >= 0)) {
      return t('admin.backup.archive.invalidRetention')
    }
    if (archiveForm.value.enabled && !archiveForm.value.days.length && !archiveForm.value.include_month_end) {
      return t('admin.backup.archive.selectDates')
    }
    return ''
  })
  const retentionPreview = computed(() => {
    if (scheduleValidationError.value) return scheduleValidationError.value
    const { retain_days: days, retain_count: count } = scheduleForm.value
    const ordinary =
      days > 0 && count > 0
        ? t('admin.backup.schedule.previewBoth', { days, count })
        : days > 0
          ? t('admin.backup.schedule.previewDays', { days })
          : count > 0
            ? t('admin.backup.schedule.previewCount', { count })
            : t('admin.backup.schedule.previewUnlimited')
    if (!archiveForm.value.enabled) return ordinary
    const dates = [
      ...[...archiveForm.value.days]
        .sort((a, b) => a - b)
        .map((day) => t('admin.backup.archive.day', { day })),
      ...(archiveForm.value.include_month_end ? [t('admin.backup.archive.monthEnd')] : []),
    ].join(', ')
    const retention =
      archiveForm.value.retain_count === 0
        ? t('admin.backup.archive.forever')
        : t('admin.backup.archive.retainLatest', { count: archiveForm.value.retain_count })
    return `${ordinary} ${t('admin.backup.archive.preview', { dates, retention })}`
  })

  // Backups
  const backups = ref<BackupRecord[]>([])
  const loadingBackups = ref(false)
  const creatingBackup = ref(false)
  const restoringId = ref('')
  const manualExpireDays = ref(14)
  const downloadParts = ref<BackupDownloadPart[]>([])
  const downloadPartsModalOpen = ref(false)

  // Polling
  const pollingTimer = ref<ReturnType<typeof setInterval> | null>(null)
  const restoringPollingTimer = ref<ReturnType<typeof setInterval> | null>(null)
  const MAX_POLL_COUNT = 900
  let disposed = false

  function updateRecordInList(updated: BackupRecord) {
    const idx = backups.value.findIndex((r) => r.id === updated.id)
    if (idx >= 0) {
      backups.value[idx] = updated
    }
  }

  function startPolling(backupId: string) {
    if (disposed) return
    stopPolling()
    let count = 0
    pollingTimer.value = setInterval(async () => {
      if (count++ >= MAX_POLL_COUNT) {
        stopPolling()
        creatingBackup.value = false
        appStore.showWarning(t('admin.backup.operations.backupRunning'))
        return
      }
      try {
        const record = await adminAPI.backup.getBackup(backupId)
        updateRecordInList(record)
        if (record.status === 'completed' || record.status === 'failed') {
          stopPolling()
          creatingBackup.value = false
          if (record.status === 'completed') {
            appStore.showSuccess(t('admin.backup.operations.backupCreated'))
          } else {
            appStore.showError(record.error_message || t('admin.backup.operations.backupFailed'))
          }
          await loadBackups()
        }
      } catch {
        // 轮询失败时不中断
      }
    }, 2000)
  }

  function stopPolling() {
    if (pollingTimer.value) {
      clearInterval(pollingTimer.value)
      pollingTimer.value = null
    }
  }

  function startRestorePolling(backupId: string) {
    if (disposed) return
    stopRestorePolling()
    let count = 0
    restoringPollingTimer.value = setInterval(async () => {
      if (count++ >= MAX_POLL_COUNT) {
        stopRestorePolling()
        restoringId.value = ''
        appStore.showWarning(t('admin.backup.operations.restoreRunning'))
        return
      }
      try {
        const record = await adminAPI.backup.getBackup(backupId)
        updateRecordInList(record)
        if (record.restore_status === 'completed' || record.restore_status === 'failed') {
          stopRestorePolling()
          restoringId.value = ''
          if (record.restore_status === 'completed') {
            appStore.showSuccess(t('admin.backup.actions.restoreSuccess'))
          } else {
            appStore.showError(record.restore_error || t('admin.backup.operations.restoreFailed'))
          }
          await loadBackups()
        }
      } catch {
        // 轮询失败时不中断
      }
    }, 2000)
  }

  function stopRestorePolling() {
    if (restoringPollingTimer.value) {
      clearInterval(restoringPollingTimer.value)
      restoringPollingTimer.value = null
    }
  }

  function handleVisibilityChange() {
    if (document.hidden) {
      stopPolling()
      stopRestorePolling()
    } else {
      // 标签页恢复时刷新列表，检查是否仍有活跃操作
      loadBackups().then(() => {
        const running = backups.value.find((r) => r.status === 'running')
        if (running) {
          creatingBackup.value = true
          startPolling(running.id)
        }
        const restoring = backups.value.find((r) => r.restore_status === 'running')
        if (restoring) {
          restoringId.value = restoring.id
          startRestorePolling(restoring.id)
        }
      })
    }
  }

  // R2 guide
  const showR2Guide = ref(false)
  const r2ConfigRows = computed(() => [
    { field: t('admin.backup.s3.endpoint'), value: 'https://<account_id>.r2.cloudflarestorage.com' },
    { field: t('admin.backup.s3.region'), value: 'auto' },
    { field: t('admin.backup.s3.bucket'), value: t('admin.backup.r2Guide.step4.bucketValue') },
    { field: t('admin.backup.s3.prefix'), value: 'backups/' },
    { field: 'Access Key ID', value: t('admin.backup.r2Guide.step4.fromStep2') },
    { field: 'Secret Access Key', value: t('admin.backup.r2Guide.step4.fromStep2') },
    { field: t('admin.backup.s3.forcePathStyle'), value: t('admin.backup.r2Guide.step4.unchecked') },
  ])

  async function loadS3Config() {
    try {
      const cfg = await adminAPI.backup.getS3Config()
      s3Form.value = {
        endpoint: cfg.endpoint || '',
        region: cfg.region || 'auto',
        bucket: cfg.bucket || '',
        access_key_id: cfg.access_key_id || '',
        secret_access_key: '',
        prefix: cfg.prefix || 'backups/',
        force_path_style: cfg.force_path_style,
      }
      s3SecretConfigured.value = Boolean(cfg.access_key_id)
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    }
  }

  async function saveS3Config() {
    savingS3.value = true
    try {
      await backupStepUp.run(() => adminAPI.backup.updateS3Config(s3Form.value))
      appStore.showSuccess(t('admin.backup.s3.saved'))
      await loadS3Config()
    } catch (error) {
      if (isStepUpCancelled(error)) {
        savingS3.value = false
        return
      }
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      savingS3.value = false
    }
  }

  async function loadImageStorageConfig() {
    try {
      const { config, secret_configured } = await adminAPI.backup.getImageStorageConfig()
      imageStorageForm.value = {
        ...config,
        prefix: config.prefix || 'images/',
        region: config.region || 'auto',
        secret_access_key: '',
      }
      imageStorageSecretConfigured.value = secret_configured
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    }
  }

  async function saveImageStorageConfig() {
    savingImageStorage.value = true
    try {
      await backupStepUp.run(() => adminAPI.backup.updateImageStorageConfig(imageStorageForm.value))
      appStore.showSuccess(t('admin.backup.imageStorage.saved'))
      await loadImageStorageConfig()
    } catch (error) {
      if (isStepUpCancelled(error)) {
        savingImageStorage.value = false
        return
      }
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      savingImageStorage.value = false
    }
  }

  async function testImageStorage() {
    testingImageStorage.value = true
    try {
      const result = await adminAPI.backup.testImageStorageConnection(imageStorageForm.value)
      if (result.ok) {
        appStore.showSuccess(result.message || t('admin.backup.s3.testSuccess'))
      } else {
        appStore.showError(result.message || t('admin.backup.s3.testFailed'))
      }
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      testingImageStorage.value = false
    }
  }

  async function testS3() {
    testingS3.value = true
    try {
      const result = await adminAPI.backup.testS3Connection(s3Form.value)
      if (result.ok) {
        appStore.showSuccess(result.message || t('admin.backup.s3.testSuccess'))
      } else {
        appStore.showError(result.message || t('admin.backup.s3.testFailed'))
      }
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      testingS3.value = false
    }
  }

  async function loadSchedule() {
    try {
      const cfg = await adminAPI.backup.getSchedule()
      scheduleForm.value = {
        enabled: cfg.enabled,
        cron_expr: cfg.cron_expr || '0 2 * * *',
        retain_days: cfg.retain_days ?? 14,
        retain_count: cfg.retain_count ?? 10,
      }
      archiveForm.value = {
        enabled: cfg.monthly_archive?.enabled ?? false,
        days: cfg.monthly_archive?.days ?? [1],
        include_month_end: cfg.monthly_archive?.include_month_end ?? false,
        retain_count: cfg.monthly_archive?.retain_count ?? 0,
      }
      savedArchive.value = cloneArchive(archiveForm.value)
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    }
  }

  async function saveSchedule() {
    if (scheduleValidationError.value) return
    savingSchedule.value = true
    try {
      const archive = archivePayload.value
      await adminAPI.backup.updateSchedule({ ...scheduleForm.value, monthly_archive: archive })
      savedArchive.value = cloneArchive(archive)
      appStore.showSuccess(t('admin.backup.schedule.saved'))
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      savingSchedule.value = false
    }
  }

  async function loadBackups() {
    loadingBackups.value = true
    try {
      const result = await adminAPI.backup.listBackups()
      backups.value = result.items || []
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    } finally {
      loadingBackups.value = false
    }
  }

  async function createBackup() {
    creatingBackup.value = true
    try {
      const record = await backupStepUp.run(() =>
        adminAPI.backup.createBackup({ expire_days: manualExpireDays.value }),
      )
      // 插入到列表顶部
      backups.value.unshift(record)
      startPolling(record.id)
    } catch (error: any) {
      if (isStepUpCancelled(error)) {
        creatingBackup.value = false
        return
      }
      if (reportStepUpBlocked(error)) {
        creatingBackup.value = false
        return
      }
      if (error?.response?.status === 409) {
        appStore.showWarning(t('admin.backup.operations.alreadyInProgress'))
      } else {
        appStore.showError(error?.message || t('errors.networkError'))
      }
      creatingBackup.value = false
    }
  }

  async function downloadBackup(id: string) {
    try {
      const result = await backupStepUp.run(() => adminAPI.backup.getDownloadURL(id))
      if (result.parts && result.parts.length > 0) {
        downloadParts.value = result.parts
        downloadPartsModalOpen.value = true
        return
      }
      if (!result.url) {
        throw new Error(t('admin.backup.actions.downloadFailed'))
      }
      // 预签名 URL 带 attachment disposition，同页 anchor 导航直接触发下载；
      // 不用 window.open：step-up 弹窗 await 会耗尽瞬态用户激活，新标签页会被浏览器拦截。
      const link = document.createElement('a')
      link.href = result.url
      link.rel = 'noopener'
      link.click()
    } catch (error) {
      if (isStepUpCancelled(error)) return
      if (reportStepUpBlocked(error)) return
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    }
  }

  function closeDownloadParts() {
    downloadPartsModalOpen.value = false
    downloadParts.value = []
  }

  async function restoreBackup(id: string) {
    if (!window.confirm(t('admin.backup.actions.restoreConfirm'))) return
    const password = window.prompt(t('admin.backup.actions.restorePasswordPrompt'))
    if (!password) return
    restoringId.value = id
    try {
      const record = await backupStepUp.run(() => adminAPI.backup.restoreBackup(id, password))
      updateRecordInList(record)
      startRestorePolling(id)
    } catch (error: any) {
      restoringId.value = ''
      if (isStepUpCancelled(error)) return
      if (reportStepUpBlocked(error)) return
      // apiClient 拦截器把 HTTP 错误归一化为顶层 { status } 平面对象（无 response 字段）
      if (error?.status === 409 || error?.response?.status === 409) {
        appStore.showWarning(t('admin.backup.operations.restoreRunning'))
      } else {
        appStore.showError(error?.message || t('errors.networkError'))
      }
    }
  }

  async function removeBackup(id: string) {
    const archived = !!backups.value.find((record) => record.id === id)?.monthly_archive
    if (
      !window.confirm(
        t(archived ? 'admin.backup.archive.deleteConfirm' : 'admin.backup.actions.deleteConfirm'),
      )
    )
      return
    try {
      await adminAPI.backup.deleteBackup(id, archived)
      appStore.showSuccess(t('admin.backup.actions.deleted'))
      await loadBackups()
    } catch (error) {
      appStore.showError((error as { message?: string })?.message || t('errors.networkError'))
    }
  }

  function statusClass(status: string): string {
    switch (status) {
      case 'completed':
        return 'views-admin-backup-view__state'
      case 'running':
        return 'views-admin-backup-view__state-2'
      case 'failed':
        return 'views-admin-backup-view__state-3'
      default:
        return 'views-admin-backup-view__state-4'
    }
  }

  function formatSize(bytes: number): string {
    if (!bytes || bytes <= 0) return '-'
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  function formatDate(value?: string): string {
    if (!value) return '-'
    const date = new Date(value)
    if (Number.isNaN(date.getTime())) return value
    return formatDateWithOptions(date, undefined, undefined)
  }

  onMounted(async () => {
    document.addEventListener('visibilitychange', handleVisibilityChange)
    await Promise.all([loadS3Config(), loadImageStorageConfig(), loadSchedule(), loadBackups()])

    // 如果有正在 running 的备份，恢复轮询
    const runningBackup = backups.value.find((r) => r.status === 'running')
    if (runningBackup) {
      creatingBackup.value = true
      startPolling(runningBackup.id)
    }
    const restoringBackup = backups.value.find((r) => r.restore_status === 'running')
    if (restoringBackup) {
      restoringId.value = restoringBackup.id
      startRestorePolling(restoringBackup.id)
    }
  })

  onBeforeUnmount(() => {
    disposed = true
    stopPolling()
    stopRestorePolling()
    document.removeEventListener('visibilitychange', handleVisibilityChange)
  })

  const $ = ui.bindings({
    t,
    showR2Guide,
    s3Form,
    s3SecretConfigured,
    testingS3,
    testS3,
    savingS3,
    saveS3Config,
    imageStorageForm,
    imageStorageSecretConfigured,
    testingImageStorage,
    testImageStorage,
    savingImageStorage,
    saveImageStorageConfig,
    scheduleForm,
    archiveForm,
    scheduleValidationError,
    retentionPreview,
    savingSchedule,
    saveSchedule,
    manualExpireDays,
    creatingBackup,
    createBackup,
    loadingBackups,
    loadBackups,
    backups,
    statusClass,
    formatSize,
    formatDate,
    downloadBackup,
    restoringId,
    restoreBackup,
    removeBackup,
    r2ConfigRows,
    downloadPartsModalOpen,
    closeDownloadParts,
    downloadParts,
    backupStepUp,
  })
  return () => (
    <>
      {
        <div data-s-776baf502="" className="views-admin-backup-view__panel settings-backup-content">
          {
            <div data-s-776baf502="" className="views-admin-backup-view__panel-2 card-body card">
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-3">
                  {
                    <div data-s-776baf502="">
                      {
                        <h3 data-s-776baf502="" className="views-admin-backup-view__heading">
                          {ui.text($.t('admin.backup.s3.title'))}
                        </h3>
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description">
                          {ui.text($.t('admin.backup.s3.descriptionPrefix'))}{' '}
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-776baf502': '',
                                variant: 'ghost',
                                type: 'button',
                                className: 'views-admin-backup-view__action',
                                onClick: () => {
                                  $.showR2Guide = true
                                },
                              })}
                            >
                              {'Cloudflare R2'}
                            </LiquidButton>
                          }{' '}
                          {ui.text($.t('admin.backup.s3.descriptionSuffix'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-4">
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.endpoint'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: 'https://<account_id>.r2.cloudflarestorage.com',
                            },
                            ui.control(
                              'input',
                              '',
                              $.s3Form.endpoint,
                              ($next: any) => {
                                $.s3Form.endpoint = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.region'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: 'auto',
                            },
                            ui.control(
                              'input',
                              '',
                              $.s3Form.region,
                              ($next: any) => {
                                $.s3Form.region = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.bucket'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { 'data-s-776baf502': '', className: 'views-admin-backup-view__field input' },
                            ui.control(
                              'input',
                              '',
                              $.s3Form.bucket,
                              ($next: any) => {
                                $.s3Form.bucket = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.prefix'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: 'backups/',
                            },
                            ui.control(
                              'input',
                              '',
                              $.s3Form.prefix,
                              ($next: any) => {
                                $.s3Form.prefix = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.accessKeyId'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            { 'data-s-776baf502': '', className: 'views-admin-backup-view__field input' },
                            ui.control(
                              'input',
                              '',
                              $.s3Form.access_key_id,
                              ($next: any) => {
                                $.s3Form.access_key_id = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.s3.secretAccessKey'))}
                        </label>
                      }
                      {
                        <LiquidInput passwordToggle={false}
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              type: 'password',
                              className: 'views-admin-backup-view__field input',
                              placeholder: $.s3SecretConfigured
                                ? $.t('admin.backup.s3.secretConfigured')
                                : '',
                            },
                            ui.control(
                              'input',
                              'password',
                              $.s3Form.secret_access_key,
                              ($next: any) => {
                                $.s3Form.secret_access_key = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <label data-s-776baf502="" className="views-admin-backup-view__label-2">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            { 'data-s-776baf502': '', type: 'checkbox' },
                            ui.control(
                              'input',
                              'checkbox',
                              $.s3Form.force_path_style,
                              ($next: any) => {
                                $.s3Form.force_path_style = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span data-s-776baf502="">{ui.text($.t('admin.backup.s3.forcePathStyle'))}</span>}
                    </label>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-5">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-776baf502': '',
                        variant: 'outline',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        disabled: $.testingS3,
                        onClick: $.testS3,
                      })}
                    >
                      {ui.text($.testingS3 ? $.t('common.loading') : $.t('admin.backup.s3.testConnection'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-776baf502': '',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        disabled: $.savingS3,
                        onClick: $.saveS3Config,
                      })}
                    >
                      {ui.text($.savingS3 ? $.t('common.loading') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-776baf502="" className="views-admin-backup-view__panel-2 card-body card">
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-3">
                  {
                    <div data-s-776baf502="">
                      {
                        <h3 data-s-776baf502="" className="views-admin-backup-view__heading">
                          {ui.text($.t('admin.backup.imageStorage.title'))}
                        </h3>
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description">
                          {ui.text($.t('admin.backup.imageStorage.description'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <label data-s-776baf502="" className="views-admin-backup-view__label-3">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            { 'data-s-776baf502': '', type: 'checkbox' },
                            ui.control(
                              'input',
                              'checkbox',
                              $.imageStorageForm.enabled,
                              ($next: any) => {
                                $.imageStorageForm.enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span data-s-776baf502="">{ui.text($.t('admin.backup.imageStorage.enabled'))}</span>}
                    </label>
                  }
                </div>
              }
              {
                <label data-s-776baf502="" className="views-admin-backup-view__label-3">
                  {
                    <LiquidCheckboxField
                      {...ui.props(
                        { 'data-s-776baf502': '', type: 'checkbox' },
                        ui.control(
                          'input',
                          'checkbox',
                          $.imageStorageForm.reuse_backup_s3,
                          ($next: any) => {
                            $.imageStorageForm.reuse_backup_s3 = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {<span data-s-776baf502="">{ui.text($.t('admin.backup.imageStorage.reuseBackupS3'))}</span>}
                </label>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-6">
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.imageStorage.bucket'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: $.imageStorageForm.reuse_backup_s3
                                ? $.t('admin.backup.imageStorage.bucketInherited')
                                : '',
                            },
                            ui.control(
                              'input',
                              '',
                              $.imageStorageForm.bucket,
                              ($next: any) => {
                                $.imageStorageForm.bucket = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.imageStorage.prefix'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: 'images/',
                            },
                            ui.control(
                              'input',
                              '',
                              $.imageStorageForm.prefix,
                              ($next: any) => {
                                $.imageStorageForm.prefix = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {!$.imageStorageForm.reuse_backup_s3 ? (
                    <>
                      {
                        <div data-s-776baf502="">
                          {
                            <label data-s-776baf502="" className="views-admin-backup-view__label">
                              {ui.text($.t('admin.backup.s3.endpoint'))}
                            </label>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-776baf502': '',
                                  className: 'views-admin-backup-view__field input',
                                  placeholder: 'https://<account_id>.r2.cloudflarestorage.com',
                                },
                                ui.control(
                                  'input',
                                  '',
                                  $.imageStorageForm.endpoint,
                                  ($next: any) => {
                                    $.imageStorageForm.endpoint = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-776baf502="">
                          {
                            <label data-s-776baf502="" className="views-admin-backup-view__label">
                              {ui.text($.t('admin.backup.s3.region'))}
                            </label>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-776baf502': '',
                                  className: 'views-admin-backup-view__field input',
                                  placeholder: 'auto',
                                },
                                ui.control(
                                  'input',
                                  '',
                                  $.imageStorageForm.region,
                                  ($next: any) => {
                                    $.imageStorageForm.region = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-776baf502="">
                          {
                            <label data-s-776baf502="" className="views-admin-backup-view__label">
                              {ui.text($.t('admin.backup.s3.accessKeyId'))}
                            </label>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                { 'data-s-776baf502': '', className: 'views-admin-backup-view__field input' },
                                ui.control(
                                  'input',
                                  '',
                                  $.imageStorageForm.access_key_id,
                                  ($next: any) => {
                                    $.imageStorageForm.access_key_id = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-776baf502="">
                          {
                            <label data-s-776baf502="" className="views-admin-backup-view__label">
                              {ui.text($.t('admin.backup.s3.secretAccessKey'))}
                            </label>
                          }
                          {
                            <LiquidInput passwordToggle={false}
                              {...ui.dom(
                                {
                                  'data-s-776baf502': '',
                                  type: 'password',
                                  className: 'views-admin-backup-view__field input',
                                  placeholder: $.imageStorageSecretConfigured
                                    ? $.t('admin.backup.s3.secretConfigured')
                                    : '',
                                },
                                ui.control(
                                  'input',
                                  'password',
                                  $.imageStorageForm.secret_access_key,
                                  ($next: any) => {
                                    $.imageStorageForm.secret_access_key = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label-2">
                          {
                            <LiquidCheckboxField
                              {...ui.props(
                                { 'data-s-776baf502': '', type: 'checkbox' },
                                ui.control(
                                  'input',
                                  'checkbox',
                                  $.imageStorageForm.force_path_style,
                                  ($next: any) => {
                                    $.imageStorageForm.force_path_style = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {<span data-s-776baf502="">{ui.text($.t('admin.backup.s3.forcePathStyle'))}</span>}
                        </label>
                      }
                    </>
                  ) : null}
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.imageStorage.publicBaseUrl'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: $.t('admin.backup.imageStorage.publicBaseUrlPlaceholder'),
                            },
                            ui.control(
                              'input',
                              '',
                              $.imageStorageForm.public_base_url,
                              ($next: any) => {
                                $.imageStorageForm.public_base_url = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.imageStorage.presignExpiryHours'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              type: 'number',
                              min: '1',
                              className: 'views-admin-backup-view__field input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.imageStorageForm.presign_expiry_hours,
                              ($next: any) => {
                                $.imageStorageForm.presign_expiry_hours = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-5">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-776baf502': '',
                        variant: 'outline',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        disabled: $.testingImageStorage,
                        onClick: $.testImageStorage,
                      })}
                    >
                      {ui.text(
                        $.testingImageStorage ? $.t('common.loading') : $.t('admin.backup.s3.testConnection'),
                      )}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-776baf502': '',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        disabled: $.savingImageStorage,
                        onClick: $.saveImageStorageConfig,
                      })}
                    >
                      {ui.text($.savingImageStorage ? $.t('common.loading') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-776baf502="" className="views-admin-backup-view__panel-2 card-body card">
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-7">
                  {
                    <h3 data-s-776baf502="" className="views-admin-backup-view__heading">
                      {ui.text($.t('admin.backup.schedule.title'))}
                    </h3>
                  }
                  {
                    <p data-s-776baf502="" className="views-admin-backup-view__description">
                      {ui.text($.t('admin.backup.schedule.description'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-4">
                  {
                    <label data-s-776baf502="" className="views-admin-backup-view__label-2">
                      {
                        <LiquidCheckboxField
                          {...ui.props(
                            { 'data-s-776baf502': '', type: 'checkbox' },
                            ui.control(
                              'input',
                              'checkbox',
                              $.scheduleForm.enabled,
                              ($next: any) => {
                                $.scheduleForm.enabled = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {<span data-s-776baf502="">{ui.text($.t('admin.backup.schedule.enabled'))}</span>}
                    </label>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.schedule.cronExpr'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              className: 'views-admin-backup-view__field input',
                              placeholder: '0 2 * * *',
                            },
                            ui.control(
                              'input',
                              '',
                              $.scheduleForm.cron_expr,
                              ($next: any) => {
                                $.scheduleForm.cron_expr = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description-2">
                          {ui.text($.t('admin.backup.schedule.cronHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.schedule.retainDays'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              type: 'number',
                              min: '0',
                              className: 'views-admin-backup-view__field input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.scheduleForm.retain_days,
                              ($next: any) => {
                                $.scheduleForm.retain_days = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description-2">
                          {ui.text($.t('admin.backup.schedule.retainDaysHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="">
                      {
                        <label data-s-776baf502="" className="views-admin-backup-view__label">
                          {ui.text($.t('admin.backup.schedule.retainCount'))}
                        </label>
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-776baf502': '',
                              type: 'number',
                              min: '0',
                              className: 'views-admin-backup-view__field input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.scheduleForm.retain_count,
                              ($next: any) => {
                                $.scheduleForm.retain_count = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description-2">
                          {ui.text($.t('admin.backup.schedule.retainCountHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <BackupArchiveSettings
                  {...ui.props({
                    'data-s-776baf502': '',
                    modelValue: $.archiveForm,
                    onUpdateModelValue: ($next: any) => {
                      $.archiveForm = $next
                    },
                  })}
                />
              }
              {$.scheduleValidationError ? (
                <p data-s-776baf502="" role="alert">
                  {ui.text($.scheduleValidationError)}
                </p>
              ) : null}
              {<p data-s-776baf502="">{ui.text($.retentionPreview)}</p>}
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-8">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-776baf502': '',
                        size: 'sm',
                        type: 'button',
                        className: '',
                        disabled: $.savingSchedule,
                        onClick: $.saveSchedule,
                      })}
                    >
                      {ui.text($.savingSchedule ? $.t('common.loading') : $.t('common.save'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-776baf502="" className="views-admin-backup-view__panel-2 card-body card">
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-3">
                  {
                    <div data-s-776baf502="">
                      {
                        <h3 data-s-776baf502="" className="views-admin-backup-view__heading">
                          {ui.text($.t('admin.backup.operations.title'))}
                        </h3>
                      }
                      {
                        <p data-s-776baf502="" className="views-admin-backup-view__description">
                          {ui.text($.t('admin.backup.operations.description'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="" className="views-admin-backup-view__panel-9">
                      {
                        <div data-s-776baf502="" className="views-admin-backup-view__panel-10">
                          {
                            <label data-s-776baf502="" className="views-admin-backup-view__label-4">
                              {ui.text($.t('admin.backup.operations.expireDays'))}
                            </label>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-776baf502': '',
                                  type: 'number',
                                  min: '0',
                                  className: 'views-admin-backup-view__field-2 input',
                                },
                                ui.control(
                                  'input',
                                  'number',
                                  $.manualExpireDays,
                                  ($next: any) => {
                                    $.manualExpireDays = $next
                                  },
                                  ['number'],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-776baf502': '',
                            size: 'sm',
                            type: 'button',
                            className: '',
                            disabled: $.creatingBackup,
                            onClick: $.createBackup,
                          })}
                        >
                          {ui.text(
                            $.creatingBackup
                              ? $.t('admin.backup.operations.backing')
                              : $.t('admin.backup.operations.createBackup'),
                          )}
                        </LiquidButton>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-776baf502': '',
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            className: '',
                            disabled: $.loadingBackups,
                            onClick: $.loadBackups,
                          })}
                        >
                          {ui.text($.loadingBackups ? $.t('common.loading') : $.t('common.refresh'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="views-admin-backup-view__panel-11">
                  {
                    <table data-s-776baf502="" className="views-admin-backup-view__table">
                      {
                        <thead data-s-776baf502="">
                          {
                            <tr data-s-776baf502="" className="views-admin-backup-view__row">
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {'ID'}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.status'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.fileName'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.size'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.parts'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.expiresAt'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.triggeredBy'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-2">
                                  {ui.text($.t('admin.backup.columns.startedAt'))}
                                </th>
                              }
                              {
                                <th data-s-776baf502="" className="views-admin-backup-view__heading-3">
                                  {ui.text($.t('admin.backup.columns.actions'))}
                                </th>
                              }
                            </tr>
                          }
                        </thead>
                      }
                      {
                        <tbody data-s-776baf502="">
                          {ui.list($.backups, (record) => (
                            <tr
                              key={record.id}
                              data-s-776baf502=""
                              className="views-admin-backup-view__row-2"
                            >
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell">
                                  {ui.text(record.id)}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-2">
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-776baf502': '',
                                        className: [
                                          'views-admin-backup-view__text',
                                          $.statusClass(record.status),
                                        ],
                                      })}
                                    >
                                      {ui.text(
                                        record.status === 'running' && record.progress
                                          ? $.t(`admin.backup.progress.${record.progress}`)
                                          : $.t(`admin.backup.status.${record.status}`),
                                      )}
                                    </span>
                                  }
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text(record.file_name)}
                                  {record.monthly_archive ? (
                                    <span data-s-776baf502="" className="badge">
                                      {ui.text($.t('admin.backup.archive.badge'))}
                                    </span>
                                  ) : null}
                                  {record.monthly_archive ? (
                                    <div data-s-776baf502="">
                                      {ui.text(record.monthly_archive.dates.join(' / '))}
                                    </div>
                                  ) : null}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text($.formatSize(record.size_bytes))}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text(record.parts?.length || (record.status === 'running' ? '-' : 1))}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text(
                                    record.monthly_archive
                                      ? record.monthly_archive.retain_count === 0
                                        ? $.t('admin.backup.archive.forever')
                                        : $.t('admin.backup.archive.retainLatest', {
                                            count: record.monthly_archive.retain_count,
                                          })
                                      : record.expires_at
                                        ? $.formatDate(record.expires_at)
                                        : $.t('admin.backup.neverExpire'),
                                  )}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text(
                                    record.triggered_by === 'scheduled'
                                      ? $.t('admin.backup.trigger.scheduled')
                                      : $.t('admin.backup.trigger.manual'),
                                  )}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-3">
                                  {ui.text($.formatDate(record.started_at))}
                                </td>
                              }
                              {
                                <td data-s-776baf502="" className="views-admin-backup-view__cell-4">
                                  {
                                    <div data-s-776baf502="" className="views-admin-backup-view__panel-12">
                                      {record.status === 'completed' ? (
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-776baf502': '',
                                            variant: 'outline',
                                            type: 'button',
                                            size: 'xs', className: '',
                                            onClick: () => {
                                              $.downloadBackup(record.id)
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.backup.actions.download'))}
                                        </LiquidButton>
                                      ) : null}
                                      {record.status === 'completed' ? (
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-776baf502': '',
                                            variant: 'outline',
                                            type: 'button',
                                            size: 'xs', className: '',
                                            disabled: $.restoringId === record.id,
                                            onClick: () => {
                                              $.restoreBackup(record.id)
                                            },
                                          })}
                                        >
                                          {ui.text(
                                            $.restoringId === record.id
                                              ? $.t('common.loading')
                                              : $.t('admin.backup.actions.restore'),
                                          )}
                                        </LiquidButton>
                                      ) : null}
                                      {record.status !== 'running' ? (
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-776baf502': '',
                                            variant: 'destructive',
                                            type: 'button',
                                            size: 'xs', className: '',
                                            onClick: () => {
                                              $.removeBackup(record.id)
                                            },
                                          })}
                                        >
                                          {ui.text($.t('common.delete'))}
                                        </LiquidButton>
                                      ) : null}
                                    </div>
                                  }
                                </td>
                              }
                            </tr>
                          ))}
                          {$.backups.length === 0 ? (
                            <tr data-s-776baf502="">
                              {
                                <td
                                  {...ui.dom({
                                    'data-s-776baf502': '',
                                    colSpan: '9',
                                    className: 'views-admin-backup-view__cell-5',
                                  })}
                                >
                                  {ui.text($.t('admin.backup.empty'))}
                                </td>
                              }
                            </tr>
                          ) : null}
                        </tbody>
                      }
                    </table>
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-776baf502': '',
            show: $.showR2Guide,
            title: $.t('admin.backup.r2Guide.title'),
            width: 'wide',
            closeOnClickOutside: true,
            onClose: () => {
              $.showR2Guide = false
            },
            slots: {
              footer: () => (
                <LiquidButton
                  {...ui.props({
                    'data-s-776baf502': '',
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: '',
                    onClick: () => {
                      $.showR2Guide = false
                    },
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              ),
            },
          })}
        >
          {
            <div data-s-776baf502="" className="r2-guide-dialog">
              {
                <p data-s-776baf502="" className="r2-guide-dialog__intro">
                  {ui.text($.t('admin.backup.r2Guide.intro'))}
                </p>
              }
              {
                <div data-s-776baf502="" className="r2-guide-step">
                  {
                    <div data-s-776baf502="" className="r2-guide-step__header">
                      {
                        <span data-s-776baf502="" className="r2-guide-step__badge">
                          {'1'}
                        </span>
                      }
                      {
                        <h4 data-s-776baf502="" className="r2-guide-step__title">
                          {ui.text($.t('admin.backup.r2Guide.step1.title'))}
                        </h4>
                      }
                    </div>
                  }
                  {
                    <ol data-s-776baf502="" className="r2-guide-step__list">
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step1.line1'))}</li>}
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step1.line2'))}</li>}
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step1.line3'))}</li>}
                    </ol>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="r2-guide-step">
                  {
                    <div data-s-776baf502="" className="r2-guide-step__header">
                      {
                        <span data-s-776baf502="" className="r2-guide-step__badge">
                          {'2'}
                        </span>
                      }
                      {
                        <h4 data-s-776baf502="" className="r2-guide-step__title">
                          {ui.text($.t('admin.backup.r2Guide.step2.title'))}
                        </h4>
                      }
                    </div>
                  }
                  {
                    <ol data-s-776baf502="" className="r2-guide-step__list">
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step2.line1'))}</li>}
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step2.line2'))}</li>}
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step2.line3'))}</li>}
                      {<li data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step2.line4'))}</li>}
                    </ol>
                  }
                  {
                    <div data-s-776baf502="" className="r2-guide-alert r2-guide-alert--warning">
                      {
                        <Icon
                          {...ui.props({ 'data-s-776baf502': '', name: 'exclamationTriangle', size: 'xs' })}
                        />
                      }
                      {<span data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.step2.warning'))}</span>}
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="r2-guide-step">
                  {
                    <div data-s-776baf502="" className="r2-guide-step__header">
                      {
                        <span data-s-776baf502="" className="r2-guide-step__badge">
                          {'3'}
                        </span>
                      }
                      {
                        <h4 data-s-776baf502="" className="r2-guide-step__title">
                          {ui.text($.t('admin.backup.r2Guide.step3.title'))}
                        </h4>
                      }
                    </div>
                  }
                  {
                    <p data-s-776baf502="" className="r2-guide-step__desc">
                      {ui.text($.t('admin.backup.r2Guide.step3.desc'))}
                    </p>
                  }
                  {
                    <div data-s-776baf502="" className="r2-guide-code-box">
                      {
                        <code data-s-776baf502="">
                          {'https://<'}
                          {ui.text($.t('admin.backup.r2Guide.step3.accountId'))}
                          {'>.r2.cloudflarestorage.com'}
                        </code>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="r2-guide-step">
                  {
                    <div data-s-776baf502="" className="r2-guide-step__header">
                      {
                        <span data-s-776baf502="" className="r2-guide-step__badge">
                          {'4'}
                        </span>
                      }
                      {
                        <h4 data-s-776baf502="" className="r2-guide-step__title">
                          {ui.text($.t('admin.backup.r2Guide.step4.title'))}
                        </h4>
                      }
                    </div>
                  }
                  {
                    <div data-s-776baf502="" className="r2-guide-table-wrap">
                      {
                        <table data-s-776baf502="" className="table r2-guide-table">
                          {
                            <tbody data-s-776baf502="">
                              {ui.list($.r2ConfigRows, (row, i) => (
                                <tr key={i} data-s-776baf502="">
                                  {
                                    <td data-s-776baf502="" className="r2-guide-table__key">
                                      {ui.text(row.field)}
                                    </td>
                                  }
                                  {
                                    <td data-s-776baf502="" className="r2-guide-table__val">
                                      {<code data-s-776baf502="">{ui.text(row.value)}</code>}
                                    </td>
                                  }
                                </tr>
                              ))}
                            </tbody>
                          }
                        </table>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-776baf502="" className="r2-guide-alert r2-guide-alert--info">
                  {<Icon {...ui.props({ 'data-s-776baf502': '', name: 'infoCircle', size: 'xs' })} />}
                  {<span data-s-776baf502="">{ui.text($.t('admin.backup.r2Guide.freeTier'))}</span>}
                </div>
              }
            </div>
          }
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-776baf502': '',
            show: $.downloadPartsModalOpen,
            title: $.t('admin.backup.actions.downloadParts'),
            width: 'normal',
            closeOnClickOutside: true,
            onClose: $.closeDownloadParts,
            slots: {
              footer: () => (
                <LiquidButton
                  {...ui.props({
                    'data-s-776baf502': '',
                    variant: 'outline',
                    size: 'sm',
                    type: 'button',
                    className: '',
                    onClick: $.closeDownloadParts,
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              ),
            },
          })}
        >
          {
            <div data-s-776baf502="" className="parts-dialog">
              {
                <p data-s-776baf502="" className="parts-dialog__hint">
                  {ui.text($.t('admin.backup.actions.downloadPartsHint'))}
                </p>
              }
              {
                <div data-s-776baf502="" className="parts-dialog__list">
                  {ui.list($.downloadParts, (part) => (
                    <div key={part.index} data-s-776baf502="" className="parts-dialog__item">
                      {
                        <div data-s-776baf502="" className="parts-dialog__meta">
                          {
                            <span data-s-776baf502="" className="parts-dialog__name">
                              {ui.text(
                                $.t('admin.backup.actions.partLabel', {
                                  index: part.index,
                                }),
                              )}
                            </span>
                          }
                          {
                            <span data-s-776baf502="" className="parts-dialog__size">
                              {ui.text($.formatSize(part.size_bytes))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <a
                          {...ui.dom({
                            'data-s-776baf502': '',
                            href: part.url,
                            className: buttonVariants({ variant: 'outline', size: 'xs' }),
                            rel: 'noopener',
                          })}
                        >
                          {ui.text($.t('admin.backup.actions.download'))}
                        </a>
                      }
                    </div>
                  ))}
                </div>
              }
            </div>
          }
        </BaseDialog>
      }
      {<TotpStepUpDialog {...ui.props({ 'data-s-776baf502': '', controller: $.backupStepUp })} />}
    </>
  )
})
