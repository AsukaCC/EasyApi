import { LiquidButton } from '@/components/liquid'
import { formatDateValue } from '@/utils/datetime'
import DateTimePicker from '@/components/common/DateTimePicker'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { ref, reactive, computed, onMounted, onUnmounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { Proxy, ProxyAccountSummary, ProxyProtocol, ProxyQualityCheckResult } from '@/types'
import type { Column } from '@/components/common/types'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import EmptyState from '@/components/common/EmptyState'
import ImportDataModal from '@/components/admin/proxy/ImportDataModal'
import Select from '@/components/common/Select'
import ProxyAdBanner from '@/components/common/ProxyAdBanner'
import Icon from '@/components/icons/Icon'
import PlatformTypeBadge from '@/components/common/PlatformTypeBadge'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import { useClipboard } from '@/composables/useClipboard'
import { useSwipeSelect } from '@/composables/useSwipeSelect'
import { useTableSelection } from '@/composables/useTableSelection'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { formatDateTime } from '@/utils/format'
import { proxyExpiryBadgeClass, proxyExpiryLabelKey } from '@/utils/proxyExpiry'
import './ProxiesView.css'

import * as ui from '@/ui/view'

export default ui.view('ProxiesView', [], [], [], (ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard } = useClipboard()

  const columns = computed<Column[]>(() => [
    { key: 'select', label: '', sortable: false },
    { key: 'name', label: t('admin.proxies.columns.name'), sortable: true },
    { key: 'protocol', label: t('admin.proxies.columns.protocol'), sortable: true },
    { key: 'address', label: t('admin.proxies.columns.address'), sortable: false },
    { key: 'auth', label: t('admin.proxies.columns.auth'), sortable: false },
    { key: 'location', label: t('admin.proxies.columns.location'), sortable: false },
    { key: 'account_count', label: t('admin.proxies.columns.accounts'), sortable: true },
    { key: 'latency', label: t('admin.proxies.columns.latency'), sortable: false },
    { key: 'expiry', label: t('admin.proxies.columns.expiry'), sortable: true },
    { key: 'created_at', label: t('admin.proxies.columns.createdAt'), sortable: true },
    { key: 'status', label: t('admin.proxies.columns.status'), sortable: true },
    { key: 'actions', label: t('admin.proxies.columns.actions'), sortable: false },
  ])

  // Filter options
  const protocolOptions = computed(() => [
    { value: '', label: t('admin.proxies.allProtocols') },
    { value: 'http', label: 'HTTP' },
    { value: 'https', label: 'HTTPS' },
    { value: 'socks5', label: 'SOCKS5' },
    { value: 'socks5h', label: 'SOCKS5H' },
  ])

  const statusOptions = computed(() => [
    { value: '', label: t('admin.proxies.allStatus') },
    { value: 'active', label: t('admin.accounts.status.active') },
    { value: 'inactive', label: t('admin.accounts.status.inactive') },
    { value: 'expired', label: t('admin.proxies.expired') },
  ])

  // Form options
  const protocolSelectOptions = computed(() => [
    { value: 'http', label: t('admin.proxies.protocols.http') },
    { value: 'https', label: t('admin.proxies.protocols.https') },
    { value: 'socks5', label: t('admin.proxies.protocols.socks5') },
    { value: 'socks5h', label: t('admin.proxies.protocols.socks5h') },
  ])

  const editStatusOptions = computed(() => [
    { value: 'active', label: t('admin.accounts.status.active') },
    { value: 'inactive', label: t('admin.accounts.status.inactive') },
  ])

  const proxies = ref<Proxy[]>([])
  const visiblePasswordIds = reactive(new Set<string>())
  const copyMenuProxyId = ref<string | null>(null)
  const loading = ref(true)
  const searchQuery = ref('')
  const filters = reactive({
    protocol: '',
    status: '',
  })
  const pagination = reactive({
    page: 1,
    page_size: getPersistedPageSize(),
    total: 0,
    pages: 0,
  })
  const sortState = reactive({
    sort_by: 'id',
    sort_order: 'desc' as 'asc' | 'desc',
  })

  const showCreateModal = ref(false)
  const createPasswordVisible = ref(false)
  const showEditModal = ref(false)
  const editPasswordVisible = ref(false)
  const editPasswordDirty = ref(false)
  const showImportData = ref(false)
  const showDeleteDialog = ref(false)
  const showBatchDeleteDialog = ref(false)
  const showExportDataDialog = ref(false)
  const showAccountsModal = ref(false)
  const submitting = ref(false)
  const exportingData = ref(false)
  const testingProxyIds = ref<Set<string>>(new Set())
  const qualityCheckingProxyIds = ref<Set<string>>(new Set())
  const batchTesting = ref(false)
  const batchQualityChecking = ref(false)
  const proxyTableRef = ref<HTMLElement | null>(null)
  const {
    selectedSet: selectedProxyIds,
    selectedCount,
    allVisibleSelected,
    isSelected,
    select,
    deselect,
    clear: clearSelectedProxies,
    removeMany: removeSelectedProxies,
    toggleVisible,
    batchUpdate,
  } = useTableSelection<Proxy>({
    rows: proxies,
    getId: (proxy) => proxy.id,
  })
  useSwipeSelect(proxyTableRef, {
    isSelected,
    select,
    deselect,
    batchUpdate,
  })
  const accountsProxy = ref<Proxy | null>(null)
  const proxyAccounts = ref<ProxyAccountSummary[]>([])
  const accountsLoading = ref(false)
  const editingProxy = ref<Proxy | null>(null)
  const deletingProxy = ref<Proxy | null>(null)
  const showQualityReportDialog = ref(false)
  const qualityReportProxy = ref<Proxy | null>(null)
  const qualityReport = ref<ProxyQualityCheckResult | null>(null)

  // Batch import state
  const createMode = ref<'standard' | 'batch'>('standard')
  const batchInput = ref('')
  const batchParseResult = reactive({
    total: 0,
    valid: 0,
    invalid: 0,
    duplicate: 0,
    proxies: [] as Array<{
      protocol: ProxyProtocol
      host: string
      port: number
      username: string
      password: string
    }>,
  })

  const createForm = reactive({
    name: '',
    protocol: 'http' as ProxyProtocol,
    host: '',
    port: 8080,
    username: '',
    password: '',
    expires_at: '' as string,
    fallback_mode: 'none' as 'none' | 'proxy' | 'direct',
    backup_proxy_id: null as string | null,
    expiry_warn_days: 7 as number,
  })

  const editForm = reactive({
    name: '',
    protocol: 'http' as ProxyProtocol,
    host: '',
    port: 8080,
    username: '',
    password: '',
    status: 'active' as 'active' | 'inactive' | 'expired',
    expires_at: '' as string,
    fallback_mode: 'none' as 'none' | 'proxy' | 'direct',
    backup_proxy_id: null as string | null,
    expiry_warn_days: 7 as number,
  })

  const allProxiesForBackup = ref<Proxy[]>([])
  const loadBackupProxyOptions = async () => {
    allProxiesForBackup.value = await adminAPI.proxies.getAllWithCount()
  }
  const backupProxyOptions = (excludeId?: string) =>
    allProxiesForBackup.value
      .filter((p) => p.id !== excludeId)
      .map((p) => ({ label: `${p.name} (${p.host}:${p.port})`, value: p.id }))

  let abortController: AbortController | null = null

  const isAbortError = (error: unknown) => {
    if (!error || typeof error !== 'object') return false
    const maybeError = error as { name?: string; code?: string }
    return maybeError.name === 'AbortError' || maybeError.code === 'ERR_CANCELED'
  }

  const toggleSelectRow = (id: string, event: Event) => {
    const target = event.target as HTMLInputElement
    if (target.checked) {
      select(id)
      return
    }
    deselect(id)
  }

  const toggleSelectAllVisible = (event: Event) => {
    const target = event.target as HTMLInputElement
    toggleVisible(target.checked)
  }

  const buildProxyQueryFilters = () => ({
    protocol: filters.protocol || undefined,
    status: (filters.status || undefined) as 'active' | 'inactive' | 'expired' | undefined,
    search: searchQuery.value || undefined,
    sort_by: sortState.sort_by,
    sort_order: sortState.sort_order,
  })

  const loadProxies = async () => {
    if (abortController) {
      abortController.abort()
    }
    const currentAbortController = new AbortController()
    abortController = currentAbortController
    loading.value = true
    try {
      const response = await adminAPI.proxies.list(
        pagination.page,
        pagination.page_size,
        buildProxyQueryFilters(),
        { signal: currentAbortController.signal },
      )
      if (currentAbortController.signal.aborted || abortController !== currentAbortController) {
        return
      }
      proxies.value = response.items
      pagination.total = response.total
      pagination.pages = response.pages
    } catch (error) {
      if (isAbortError(error)) {
        return
      }
      appStore.showError(t('admin.proxies.failedToLoad'))
      console.error('Error loading proxies:', error)
    } finally {
      if (abortController === currentAbortController) {
        loading.value = false
        abortController = null
      }
    }
  }

  let searchTimeout: ReturnType<typeof setTimeout>
  const handleSearch = () => {
    clearTimeout(searchTimeout)
    searchTimeout = setTimeout(() => {
      pagination.page = 1
      loadProxies()
    }, 300)
  }

  const handlePageChange = (page: number) => {
    pagination.page = page
    loadProxies()
  }

  const handlePageSizeChange = (pageSize: number) => {
    pagination.page_size = pageSize
    pagination.page = 1
    loadProxies()
  }

  const handleSort = (key: string, order: 'asc' | 'desc') => {
    sortState.sort_by = key
    sortState.sort_order = order
    pagination.page = 1
    loadProxies()
  }

  const closeCreateModal = () => {
    showCreateModal.value = false
    createMode.value = 'standard'
    createForm.name = ''
    createForm.protocol = 'http'
    createForm.host = ''
    createForm.port = 8080
    createForm.username = ''
    createForm.password = ''
    createForm.expires_at = ''
    createForm.fallback_mode = 'none'
    createForm.backup_proxy_id = null
    createForm.expiry_warn_days = 7
    createPasswordVisible.value = false
    batchInput.value = ''
    batchParseResult.total = 0
    batchParseResult.valid = 0
    batchParseResult.invalid = 0
    batchParseResult.duplicate = 0
    batchParseResult.proxies = []
  }

  const handleDataImported = () => {
    showImportData.value = false
    loadProxies()
  }

  // Parse proxy URL: protocol://user:pass@host:port or protocol://host:port
  const parseProxyUrl = (
    line: string,
  ): {
    protocol: ProxyProtocol
    host: string
    port: number
    username: string
    password: string
  } | null => {
    const trimmed = line.trim()
    if (!trimmed) return null

    // Regex to parse proxy URL (supports http, https, socks5, socks5h)
    const regex = /^(https?|socks5h?):\/\/(?:([^:@]+):([^@]+)@)?([^:]+):(\d+)$/i
    const match = trimmed.match(regex)

    if (!match) return null

    const [, protocol, username, password, host, port] = match
    const portNum = parseInt(port, 10)

    if (portNum < 1 || portNum > 65535) return null

    return {
      protocol: protocol.toLowerCase() as ProxyProtocol,
      host: host.trim(),
      port: portNum,
      username: username?.trim() || '',
      password: password?.trim() || '',
    }
  }

  const parseBatchInput = () => {
    const lines = batchInput.value.split('\n').filter((l) => l.trim())
    const seen = new Set<string>()
    const proxies: typeof batchParseResult.proxies = []
    let invalid = 0
    let duplicate = 0

    for (const line of lines) {
      const parsed = parseProxyUrl(line)
      if (!parsed) {
        invalid++
        continue
      }

      // Check for duplicates (same host:port:username:password)
      const key = `${parsed.host}:${parsed.port}:${parsed.username}:${parsed.password}`
      if (seen.has(key)) {
        duplicate++
        continue
      }
      seen.add(key)
      proxies.push(parsed)
    }

    batchParseResult.total = lines.length
    batchParseResult.valid = proxies.length
    batchParseResult.invalid = invalid
    batchParseResult.duplicate = duplicate
    batchParseResult.proxies = proxies
  }

  const handleBatchCreate = async () => {
    if (batchParseResult.valid === 0) return

    submitting.value = true
    try {
      const result = await adminAPI.proxies.batchCreate(batchParseResult.proxies)
      const created = result.created || 0
      const skipped = result.skipped || 0

      if (created > 0) {
        appStore.showSuccess(t('admin.proxies.batchImportSuccess', { created, skipped }))
      } else {
        appStore.showInfo(t('admin.proxies.batchImportAllSkipped', { skipped }))
      }

      closeCreateModal()
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.failedToImport'))
      console.error('Error batch creating proxies:', error)
    } finally {
      submitting.value = false
    }
  }

  const handleCreateProxy = async () => {
    if (!createForm.name.trim()) {
      appStore.showError(t('admin.proxies.nameRequired'))
      return
    }
    if (!createForm.host.trim()) {
      appStore.showError(t('admin.proxies.hostRequired'))
      return
    }
    if (createForm.port < 1 || createForm.port > 65535) {
      appStore.showError(t('admin.proxies.portInvalid'))
      return
    }
    submitting.value = true
    try {
      await adminAPI.proxies.create({
        name: createForm.name.trim(),
        protocol: createForm.protocol,
        host: createForm.host.trim(),
        port: createForm.port,
        username: createForm.username.trim() || null,
        password: createForm.password.trim() || null,
        expires_at: createForm.expires_at
          ? Math.floor(new Date(createForm.expires_at).getTime() / 1000)
          : null,
        fallback_mode: createForm.fallback_mode,
        backup_proxy_id: createForm.fallback_mode === 'proxy' ? createForm.backup_proxy_id : null,
        expiry_warn_days: createForm.expiry_warn_days,
      })
      appStore.showSuccess(t('admin.proxies.proxyCreated'))
      closeCreateModal()
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.failedToCreate'))
      console.error('Error creating proxy:', error)
    } finally {
      submitting.value = false
    }
  }

  const handleEdit = (proxy: Proxy) => {
    editingProxy.value = proxy
    editForm.name = proxy.name
    editForm.protocol = proxy.protocol
    editForm.host = proxy.host
    editForm.port = proxy.port
    editForm.username = proxy.username || ''
    editForm.password = proxy.password || ''
    editForm.status = proxy.status === 'expired' ? 'inactive' : proxy.status
    editForm.expires_at = proxy.expires_at ? proxy.expires_at.slice(0, 10) : ''
    editForm.fallback_mode = proxy.fallback_mode || 'none'
    editForm.backup_proxy_id = proxy.backup_proxy_id ?? null
    editForm.expiry_warn_days = proxy.expiry_warn_days ?? 7
    editPasswordVisible.value = false
    editPasswordDirty.value = false
    showEditModal.value = true
  }

  const closeEditModal = () => {
    showEditModal.value = false
    editingProxy.value = null
    editPasswordVisible.value = false
    editPasswordDirty.value = false
  }

  const handleUpdateProxy = async () => {
    if (!editingProxy.value) return
    if (!editForm.name.trim()) {
      appStore.showError(t('admin.proxies.nameRequired'))
      return
    }
    if (!editForm.host.trim()) {
      appStore.showError(t('admin.proxies.hostRequired'))
      return
    }
    if (editForm.port < 1 || editForm.port > 65535) {
      appStore.showError(t('admin.proxies.portInvalid'))
      return
    }

    submitting.value = true
    try {
      const updateData: any = {
        name: editForm.name.trim(),
        protocol: editForm.protocol,
        host: editForm.host.trim(),
        port: editForm.port,
        username: editForm.username.trim() || null,
        status: editForm.status,
        expires_at: editForm.expires_at ? Math.floor(new Date(editForm.expires_at).getTime() / 1000) : null,
        fallback_mode: editForm.fallback_mode,
        backup_proxy_id: editForm.fallback_mode === 'proxy' ? editForm.backup_proxy_id : null,
        expiry_warn_days: editForm.expiry_warn_days,
      }

      // Only include password if user actually modified the field
      if (editPasswordDirty.value) {
        updateData.password = editForm.password.trim() || null
      }

      await adminAPI.proxies.update(editingProxy.value.id, updateData)
      appStore.showSuccess(t('admin.proxies.proxyUpdated'))
      closeEditModal()
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.failedToUpdate'))
      console.error('Error updating proxy:', error)
    } finally {
      submitting.value = false
    }
  }

  const applyLatencyResult = (
    proxyId: string,
    result: {
      success: boolean
      latency_ms?: number
      message?: string
      ip_address?: string
      country?: string
      country_code?: string
      region?: string
      city?: string
    },
  ) => {
    const target = proxies.value.find((proxy) => proxy.id === proxyId)
    if (!target) return
    if (result.success) {
      target.latency_status = 'success'
      target.latency_ms = result.latency_ms
      target.ip_address = result.ip_address
      target.country = result.country
      target.country_code = result.country_code
      target.region = result.region
      target.city = result.city
    } else {
      target.latency_status = 'failed'
      target.latency_ms = undefined
      target.ip_address = undefined
      target.country = undefined
      target.country_code = undefined
      target.region = undefined
      target.city = undefined
    }
    target.latency_message = result.message
  }

  const summarizeQualityStatus = (result: ProxyQualityCheckResult): Proxy['quality_status'] => {
    if (result.challenge_count > 0) return 'challenge'
    if (result.failed_count > 0) return 'failed'
    if (result.warn_count > 0) return 'warn'
    return 'healthy'
  }

  const applyQualityResult = (proxyId: string, result: ProxyQualityCheckResult) => {
    const target = proxies.value.find((proxy) => proxy.id === proxyId)
    if (!target) return
    target.quality_status = summarizeQualityStatus(result)
    target.quality_score = result.score
    target.quality_grade = result.grade
    target.quality_summary = result.summary
    target.quality_checked = result.checked_at
  }

  const formatLocation = (proxy: Proxy) => {
    const parts = [proxy.country, proxy.city].filter(Boolean) as string[]
    return parts.join(' · ')
  }

  const flagUrl = (code: string) => `https://unpkg.com/flag-icons/flags/4x3/${code.toLowerCase()}.svg`

  const startTestingProxy = (proxyId: string) => {
    testingProxyIds.value = new Set([...testingProxyIds.value, proxyId])
  }

  const stopTestingProxy = (proxyId: string) => {
    const next = new Set(testingProxyIds.value)
    next.delete(proxyId)
    testingProxyIds.value = next
  }

  const startQualityCheckingProxy = (proxyId: string) => {
    qualityCheckingProxyIds.value = new Set([...qualityCheckingProxyIds.value, proxyId])
  }

  const stopQualityCheckingProxy = (proxyId: string) => {
    const next = new Set(qualityCheckingProxyIds.value)
    next.delete(proxyId)
    qualityCheckingProxyIds.value = next
  }

  const runProxyTest = async (proxyId: string, notify: boolean) => {
    startTestingProxy(proxyId)
    try {
      const result = await adminAPI.proxies.testProxy(proxyId)
      applyLatencyResult(proxyId, result)
      if (notify) {
        if (result.success) {
          const message = result.latency_ms
            ? t('admin.proxies.proxyWorkingWithLatency', { latency: result.latency_ms })
            : t('admin.proxies.proxyWorking')
          appStore.showSuccess(message)
        } else {
          appStore.showError(result.message || t('admin.proxies.proxyTestFailed'))
        }
      }
      return result
    } catch (error: any) {
      const message = error.response?.data?.detail || t('admin.proxies.failedToTest')
      applyLatencyResult(proxyId, { success: false, message })
      if (notify) {
        appStore.showError(message)
      }
      console.error('Error testing proxy:', error)
      return null
    } finally {
      stopTestingProxy(proxyId)
    }
  }

  const handleTestConnection = async (proxy: Proxy) => {
    await runProxyTest(proxy.id, true)
  }

  const handleQualityCheck = async (proxy: Proxy) => {
    startQualityCheckingProxy(proxy.id)
    try {
      const result = await adminAPI.proxies.checkProxyQuality(proxy.id)
      qualityReportProxy.value = proxy
      qualityReport.value = result
      showQualityReportDialog.value = true

      const baseStep = result.items.find((item) => item.target === 'base_connectivity')
      if (baseStep && baseStep.status === 'pass') {
        applyLatencyResult(proxy.id, {
          success: true,
          latency_ms: result.base_latency_ms,
          message: result.summary,
          ip_address: result.exit_ip,
          country: result.country,
          country_code: result.country_code,
        })
      }
      applyQualityResult(proxy.id, result)

      appStore.showSuccess(t('admin.proxies.qualityCheckDone', { score: result.score, grade: result.grade }))
    } catch (error: any) {
      const message = error.response?.data?.detail || t('admin.proxies.qualityCheckFailed')
      appStore.showError(message)
      console.error('Error checking proxy quality:', error)
    } finally {
      stopQualityCheckingProxy(proxy.id)
    }
  }

  const runBatchProxyQualityChecks = async (ids: string[]) => {
    if (ids.length === 0) return { total: 0, healthy: 0, warn: 0, challenge: 0, failed: 0 }

    const concurrency = 3
    let index = 0
    let healthy = 0
    let warn = 0
    let challenge = 0
    let failed = 0

    const worker = async () => {
      while (index < ids.length) {
        const current = ids[index]
        index++
        startQualityCheckingProxy(current)
        try {
          const result = await adminAPI.proxies.checkProxyQuality(current)
          const target = proxies.value.find((proxy) => proxy.id === current)
          if (target) {
            const baseStep = result.items.find((item) => item.target === 'base_connectivity')
            if (baseStep && baseStep.status === 'pass') {
              applyLatencyResult(current, {
                success: true,
                latency_ms: result.base_latency_ms,
                message: result.summary,
                ip_address: result.exit_ip,
                country: result.country,
                country_code: result.country_code,
              })
            }
          }
          applyQualityResult(current, result)
          if (result.challenge_count > 0) {
            challenge++
          } else if (result.failed_count > 0) {
            failed++
          } else if (result.warn_count > 0) {
            warn++
          } else {
            healthy++
          }
        } catch {
          failed++
        } finally {
          stopQualityCheckingProxy(current)
        }
      }
    }

    const workers = Array.from({ length: Math.min(concurrency, ids.length) }, () => worker())
    await Promise.all(workers)
    return {
      total: ids.length,
      healthy,
      warn,
      challenge,
      failed,
    }
  }

  const closeQualityReportDialog = () => {
    showQualityReportDialog.value = false
    qualityReportProxy.value = null
    qualityReport.value = null
  }

  const qualityStatusClass = (status: string) => {
    if (status === 'pass') return 'badge-success'
    if (status === 'warn') return 'badge-warning'
    if (status === 'challenge') return 'badge-danger'
    return 'badge-danger'
  }

  const qualityStatusLabel = (status: string) => {
    if (status === 'pass') return t('admin.proxies.qualityStatusPass')
    if (status === 'warn') return t('admin.proxies.qualityStatusWarn')
    if (status === 'challenge') return t('admin.proxies.qualityStatusChallenge')
    return t('admin.proxies.qualityStatusFail')
  }

  // 有效期「选天数」⇄ 日历联动:天数自 base 起算(创建=今天;编辑=代理创建日),本地日历日 round-trip 稳定;canonical 仍是 expires_at 日期串
  const EXPIRY_PRESETS = [7, 30, 90, 180]
  const toLocalDateStr = (dt: Date): string => {
    return formatDateValue(dt, 'YYYY-MM-DD')
  }
  // base 为空 → 今天本地 00:00;否则该日期本地 00:00
  const baseDateOrToday = (baseDateStr: string): Date => {
    const base = baseDateStr ? new Date(`${baseDateStr}T00:00:00`) : new Date()
    base.setHours(0, 0, 0, 0)
    return base
  }
  // base + N 天 → 本地 YYYY-MM-DD;N≤0/空 → '' 表示永不过期
  const addDaysToBase = (baseDateStr: string, n: number | null): string => {
    const days = Number(n)
    if (!days || days <= 0) return ''
    const dt = baseDateOrToday(baseDateStr)
    dt.setDate(dt.getDate() + days)
    return toLocalDateStr(dt)
  }
  // target 相对 base 的整天数(本地日历差,避免时区/时刻抖动)
  const daysFromBase = (baseDateStr: string, targetDateStr: string): number | null => {
    if (!targetDateStr) return null
    const target = new Date(`${targetDateStr}T00:00:00`)
    return Math.round((target.getTime() - baseDateOrToday(baseDateStr).getTime()) / 86400000)
  }
  // 编辑时有效期自「代理创建日」起算;创建时无 created_at → base='' 用今天
  const editBaseDate = computed(() =>
    editingProxy.value?.created_at ? editingProxy.value.created_at.slice(0, 10) : '',
  )
  const createExpiresDays = computed<number | null>({
    get: () => daysFromBase('', createForm.expires_at),
    set: (v) => {
      createForm.expires_at = addDaysToBase('', v)
    },
  })
  const editExpiresDays = computed<number | null>({
    get: () => daysFromBase(editBaseDate.value, editForm.expires_at),
    set: (v) => {
      editForm.expires_at = addDaysToBase(editBaseDate.value, v)
    },
  })

  const expiryLabel = (row: Proxy): string => {
    const { key, params } = proxyExpiryLabelKey(row.expires_at, row.status)
    return params ? t(key, params) : t(key)
  }

  const expiryBadgeClass = (row: Proxy): string => proxyExpiryBadgeClass(row.expires_at, row.status)

  const qualityOverallClass = (status?: string) => {
    if (status === 'healthy') return 'badge-success'
    if (status === 'warn') return 'badge-warning'
    if (status === 'challenge') return 'badge-danger'
    return 'badge-danger'
  }

  const qualityOverallLabel = (status?: string) => {
    if (status === 'healthy') return t('admin.proxies.qualityStatusHealthy')
    if (status === 'warn') return t('admin.proxies.qualityStatusWarn')
    if (status === 'challenge') return t('admin.proxies.qualityStatusChallenge')
    return t('admin.proxies.qualityStatusFail')
  }

  const qualityTargetLabel = (target: string) => {
    switch (target) {
      case 'base_connectivity':
        return t('admin.proxies.qualityTargetBase')
      case 'openai':
        return 'OpenAI'
      case 'anthropic':
        return 'Anthropic'
      case 'grok':
        return 'Grok'
      case 'kimi':
        return 'Kimi'
      case 'zhipu':
        return 'Zhipu GLM'
      case 'deepseek':
        return 'DeepSeek'
      case 'minimax':
        return 'MiniMax'
      default:
        return target
    }
  }

  const fetchAllProxiesForBatch = async (): Promise<Proxy[]> => {
    const pageSize = 200
    const result: Proxy[] = []
    let page = 1
    let totalPages = 1

    while (page <= totalPages) {
      const response = await adminAPI.proxies.list(page, pageSize, {
        protocol: filters.protocol || undefined,
        status: filters.status as any,
        search: searchQuery.value || undefined,
        sort_by: sortState.sort_by,
        sort_order: sortState.sort_order,
      })
      result.push(...response.items)
      totalPages = response.pages || 1
      page++
    }

    return result
  }

  const runBatchProxyTests = async (ids: string[]) => {
    if (ids.length === 0) return
    const concurrency = 5
    let index = 0

    const worker = async () => {
      while (index < ids.length) {
        const current = ids[index]
        index++
        await runProxyTest(current, false)
      }
    }

    const workers = Array.from({ length: Math.min(concurrency, ids.length) }, () => worker())
    await Promise.all(workers)
  }

  const handleBatchTest = async () => {
    if (batchTesting.value) return

    batchTesting.value = true
    try {
      let ids: string[] = []
      if (selectedCount.value > 0) {
        ids = Array.from(selectedProxyIds.value)
      } else {
        const allProxies = await fetchAllProxiesForBatch()
        ids = allProxies.map((proxy) => proxy.id)
      }

      if (ids.length === 0) {
        appStore.showInfo(t('admin.proxies.batchTestEmpty'))
        return
      }

      await runBatchProxyTests(ids)
      appStore.showSuccess(t('admin.proxies.batchTestDone', { count: ids.length }))
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.batchTestFailed'))
      console.error('Error batch testing proxies:', error)
    } finally {
      batchTesting.value = false
    }
  }

  const handleBatchQualityCheck = async () => {
    if (batchQualityChecking.value) return

    batchQualityChecking.value = true
    try {
      let ids: string[] = []
      if (selectedCount.value > 0) {
        ids = Array.from(selectedProxyIds.value)
      } else {
        const allProxies = await fetchAllProxiesForBatch()
        ids = allProxies.map((proxy) => proxy.id)
      }

      if (ids.length === 0) {
        appStore.showInfo(t('admin.proxies.batchQualityEmpty'))
        return
      }

      const summary = await runBatchProxyQualityChecks(ids)
      appStore.showSuccess(
        t('admin.proxies.batchQualityDone', {
          count: summary.total,
          healthy: summary.healthy,
          warn: summary.warn,
          challenge: summary.challenge,
          failed: summary.failed,
        }),
      )
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.batchQualityFailed'))
      console.error('Error batch checking quality:', error)
    } finally {
      batchQualityChecking.value = false
    }
  }

  const formatExportTimestamp = () => {
    return formatDateValue(new Date(), 'YYYYMMDDHHmmss')
  }

  const exportStepUp = useStepUp()
  const handleExportData = async () => {
    if (exportingData.value) return
    exportingData.value = true
    const options =
      selectedCount.value > 0
        ? { ids: Array.from(selectedProxyIds.value) }
        : { filters: buildProxyQueryFilters() }
    showExportDataDialog.value = false
    try {
      const dataPayload = await exportStepUp.run(() => adminAPI.proxies.exportData(options))
      const timestamp = formatExportTimestamp()
      const filename = `easysub2api-proxy-${timestamp}.json`
      const blob = new Blob([JSON.stringify(dataPayload, null, 2)], { type: 'application/json' })
      const url = URL.createObjectURL(blob)
      const link = document.createElement('a')
      link.href = url
      link.download = filename
      link.click()
      URL.revokeObjectURL(url)
      appStore.showSuccess(t('admin.proxies.dataExported'))
    } catch (error: any) {
      if (isStepUpCancelled(error)) return
      if (isStepUpBlocked(error)) {
        const reason = stepUpBlockReason(error)
        appStore.showError(
          t(
            reason === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
              ? 'stepUp.adminApiKeyForbidden'
              : 'stepUp.notEnabled',
          ),
        )
      } else {
        appStore.showError(error?.message || t('admin.proxies.dataExportFailed'))
      }
    } finally {
      exportingData.value = false
    }
  }

  const handleDelete = (proxy: Proxy) => {
    if ((proxy.account_count || 0) > 0) {
      appStore.showError(t('admin.proxies.deleteBlockedInUse'))
      return
    }
    deletingProxy.value = proxy
    showDeleteDialog.value = true
  }

  const openBatchDelete = () => {
    if (selectedCount.value === 0) {
      return
    }
    showBatchDeleteDialog.value = true
  }

  const confirmDelete = async () => {
    if (!deletingProxy.value) return

    try {
      await adminAPI.proxies.delete(deletingProxy.value.id)
      appStore.showSuccess(t('admin.proxies.proxyDeleted'))
      showDeleteDialog.value = false
      removeSelectedProxies([deletingProxy.value.id])
      deletingProxy.value = null
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.failedToDelete'))
      console.error('Error deleting proxy:', error)
    }
  }

  const confirmBatchDelete = async () => {
    const ids = Array.from(selectedProxyIds.value)
    if (ids.length === 0) {
      showBatchDeleteDialog.value = false
      return
    }

    try {
      const result = await adminAPI.proxies.batchDelete(ids)
      const deleted = result.deleted_ids?.length || 0
      const skipped = result.skipped?.length || 0

      if (deleted > 0) {
        appStore.showSuccess(t('admin.proxies.batchDeleteDone', { deleted, skipped }))
      } else if (skipped > 0) {
        appStore.showInfo(t('admin.proxies.batchDeleteSkipped', { skipped }))
      }

      clearSelectedProxies()
      showBatchDeleteDialog.value = false
      loadProxies()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.batchDeleteFailed'))
      console.error('Error batch deleting proxies:', error)
    }
  }

  const openAccountsModal = async (proxy: Proxy) => {
    accountsProxy.value = proxy
    proxyAccounts.value = []
    accountsLoading.value = true
    showAccountsModal.value = true

    try {
      proxyAccounts.value = await adminAPI.proxies.getProxyAccounts(proxy.id)
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.proxies.accountsFailed'))
      console.error('Error loading proxy accounts:', error)
    } finally {
      accountsLoading.value = false
    }
  }

  const closeAccountsModal = () => {
    showAccountsModal.value = false
    accountsProxy.value = null
    proxyAccounts.value = []
  }

  // ── Proxy URL copy ──
  function buildAuthPart(row: any): string {
    const user = row.username ? encodeURIComponent(row.username) : ''
    const pass = row.password ? encodeURIComponent(row.password) : ''
    if (user && pass) return `${user}:${pass}@`
    if (user) return `${user}@`
    if (pass) return `:${pass}@`
    return ''
  }

  function buildProxyUrl(row: any): string {
    return `${row.protocol}://${buildAuthPart(row)}${row.host}:${row.port}`
  }

  function getCopyFormats(row: any) {
    const hasAuth = row.username || row.password
    const fullUrl = buildProxyUrl(row)
    const formats = [{ label: fullUrl, value: fullUrl }]
    if (hasAuth) {
      const withoutProtocol = fullUrl.replace(/^[^:]+:\/\//, '')
      formats.push({ label: withoutProtocol, value: withoutProtocol })
    }
    formats.push({ label: `${row.host}:${row.port}`, value: `${row.host}:${row.port}` })
    return formats
  }

  function copyProxyUrl(row: any) {
    copyToClipboard(buildProxyUrl(row), t('admin.proxies.urlCopied'))
    copyMenuProxyId.value = null
  }

  function toggleCopyMenu(id: string) {
    copyMenuProxyId.value = copyMenuProxyId.value === id ? null : id
  }

  function copyFormat(value: string) {
    copyToClipboard(value, t('admin.proxies.urlCopied'))
    copyMenuProxyId.value = null
  }

  function closeCopyMenu() {
    copyMenuProxyId.value = null
  }

  onMounted(() => {
    loadProxies()
    loadBackupProxyOptions()
    document.addEventListener('click', closeCopyMenu)
  })

  onUnmounted(() => {
    clearTimeout(searchTimeout)
    abortController?.abort()
    document.removeEventListener('click', closeCopyMenu)
  })

  const $ = ui.bindings({
    loadProxies,
    loading,
    t,
    handleBatchTest,
    batchTesting,
    handleBatchQualityCheck,
    batchQualityChecking,
    showImportData,
    showExportDataDialog,
    selectedCount,
    showCreateModal,
    handleSearch,
    searchQuery,
    protocolOptions,
    filters,
    statusOptions,
    openBatchDelete,
    columns,
    proxies,
    handleSort,
    allVisibleSelected,
    toggleSelectAllVisible,
    selectedProxyIds,
    toggleSelectRow,
    copyProxyUrl,
    toggleCopyMenu,
    getCopyFormats,
    copyFormat,
    copyMenuProxyId,
    visiblePasswordIds,
    flagUrl,
    formatLocation,
    openAccountsModal,
    qualityOverallClass,
    qualityOverallLabel,
    formatDateTime,
    expiryBadgeClass,
    expiryLabel,
    testingProxyIds,
    handleTestConnection,
    qualityCheckingProxyIds,
    handleQualityCheck,
    handleEdit,
    handleDelete,
    pagination,
    handlePageChange,
    handlePageSizeChange,
    closeCreateModal,
    submitting,
    createMode,
    handleBatchCreate,
    batchParseResult,
    handleCreateProxy,
    createForm,
    protocolSelectOptions,
    createPasswordVisible,
    EXPIRY_PRESETS,
    addDaysToBase,
    createExpiresDays,
    backupProxyOptions,
    parseBatchInput,
    batchInput,
    showEditModal,
    closeEditModal,
    editingProxy,
    handleUpdateProxy,
    editForm,
    editPasswordVisible,
    editPasswordDirty,
    editStatusOptions,
    editBaseDate,
    editExpiresDays,
    showDeleteDialog,
    deletingProxy,
    confirmDelete,
    showBatchDeleteDialog,
    confirmBatchDelete,
    handleExportData,
    exportStepUp,
    handleDataImported,
    showQualityReportDialog,
    closeQualityReportDialog,
    qualityReportProxy,
    qualityReport,
    formatDateValue,
    qualityTargetLabel,
    qualityStatusClass,
    qualityStatusLabel,
    showAccountsModal,
    accountsProxy,
    closeAccountsModal,
    accountsLoading,
    proxyAccounts,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-351e75741': '',
        slots: {
          'header-actions': () => (
            <>
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    variant: 'outline',
                    onClick: $.loadProxies,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-351e75741': '',
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-proxies-view__icon-11' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    variant: 'outline',
                    onClick: $.handleBatchTest,
                    disabled: $.batchTesting || $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('admin.proxies.testConnection'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-351e75741': '',
                        name: 'play',
                        size: 'md',
                        className: 'views-admin-proxies-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.proxies.testConnection'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    variant: 'outline',
                    onClick: $.handleBatchQualityCheck,
                    disabled: $.batchQualityChecking || $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('admin.proxies.batchQualityCheck'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-351e75741': '',
                        name: 'shield',
                        size: 'md',
                        className: [
                          'views-admin-proxies-view__icon-2',
                          $.batchQualityChecking ? 'views-admin-proxies-view__icon-12' : '',
                        ],
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.proxies.batchQualityCheck'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    variant: 'outline',
                    onClick: () => {
                      $.showImportData = true
                    },
                    className: 'btn btn-secondary',
                  })}
                >
                  {ui.text($.t('admin.proxies.dataImport'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    variant: 'outline',
                    onClick: () => {
                      $.showExportDataDialog = true
                    },
                    className: 'btn btn-secondary',
                  })}
                >
                  {ui.text(
                    $.selectedCount > 0
                      ? $.t('admin.proxies.dataExportSelected')
                      : $.t('admin.proxies.dataExport'),
                  )}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-351e75741': '',
                    onClick: () => {
                      $.showCreateModal = true
                    },
                    className: 'btn btn-primary',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        'data-s-351e75741': '',
                        name: 'plus',
                        size: 'md',
                        className: 'views-admin-proxies-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.proxies.createProxy'))}
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <TablePageLayout
          {...ui.props({
            'data-s-351e75741': '',
            slots: {
              filters: () => (
                <div data-s-351e75741="" className="toolbar-surface toolbar-row">
                  {
                    <div data-s-351e75741="" className="toolbar-group toolbar-group--grow">
                      {
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-2">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: 'search',
                                size: 'md',
                                className: 'views-admin-proxies-view__icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-351e75741': '',
                                  type: 'text',
                                  placeholder: $.t('admin.proxies.searchProxies'),
                                  className: 'views-admin-proxies-view__field input',
                                  onInput: $.handleSearch,
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.searchQuery,
                                  ($next: any) => {
                                    $.searchQuery = $next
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
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-3">
                          {
                            <Select
                              {...ui.props({
                                'data-s-351e75741': '',
                                options: $.protocolOptions,
                                placeholder: $.t('admin.proxies.allProtocols'),
                                onChange: $.loadProxies,
                                modelValue: $.filters.protocol,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.protocol = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                      {
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-4">
                          {
                            <Select
                              {...ui.props({
                                'data-s-351e75741': '',
                                options: $.statusOptions,
                                placeholder: $.t('admin.proxies.allStatus'),
                                onChange: $.loadProxies,
                                modelValue: $.filters.status,
                                onUpdateModelValue: ($next: any) => {
                                  $.filters.status = $next
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-351e75741="" className="toolbar-group toolbar-group--end">
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-351e75741': '',
                            variant: 'destructive',
                            onClick: $.openBatchDelete,
                            disabled: $.selectedCount === 0,
                            className: 'btn btn-danger',
                            title: $.t('admin.proxies.batchDeleteAction'),
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: 'trash',
                                size: 'md',
                                className: 'views-admin-proxies-view__icon-2',
                              })}
                            />
                          }{' '}
                          {ui.text($.t('admin.proxies.batchDeleteAction'))}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <div
                  {...ui.dom({
                    'data-s-351e75741': '',
                    ref: ctx.attach('proxyTableRef', proxyTableRef),
                    className: 'views-admin-proxies-view__panel-6',
                  })}
                >
                  {
                    <DataTable
                      {...ui.props({
                        'data-s-351e75741': '',
                        columns: $.columns,
                        data: $.proxies,
                        loading: $.loading,
                        serverSideSort: true,
                        defaultSortKey: 'id',
                        defaultSortOrder: 'desc',
                        onSort: $.handleSort,
                        slots: {
                          'header-select': () => (
                            <input
                              {...ui.dom({
                                'data-s-351e75741': '',
                                type: 'checkbox',
                                className: 'views-admin-proxies-view__field-2',
                                checked: $.allVisibleSelected,
                                onClick: ui.event(['stop'], () => {}),
                                onNativeChange: ($event: any) => {
                                  $.toggleSelectAllVisible($event)
                                },
                              })}
                            />
                          ),
                          'cell-select': ({ row }: any) => (
                            <input
                              {...ui.dom({
                                'data-s-351e75741': '',
                                type: 'checkbox',
                                className: 'views-admin-proxies-view__field-2',
                                checked: $.selectedProxyIds.has(row.id),
                                onClick: ui.event(['stop'], () => {}),
                                onNativeChange: ($event: any) => {
                                  $.toggleSelectRow(row.id, $event)
                                },
                              })}
                            />
                          ),
                          'cell-name': ({ value }: any) => (
                            <span data-s-351e75741="" className="views-admin-proxies-view__text">
                              {ui.text(value)}
                            </span>
                          ),
                          'cell-protocol': ({ value }: any) =>
                            value ? (
                              <span
                                {...ui.dom({
                                  'data-s-351e75741': '',
                                  className: [
                                    'badge',
                                    value.startsWith('socks5') ? 'badge-primary' : 'badge-gray',
                                  ],
                                })}
                              >
                                {ui.text(value.toUpperCase())}
                              </span>
                            ) : (
                              <span data-s-351e75741="" className="views-admin-proxies-view__text-2">
                                {'-'}
                              </span>
                            ),
                          'cell-address': ({ row }: any) => (
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-7">
                              {
                                <code data-s-351e75741="" className="views-admin-proxies-view__code code">
                                  {ui.text(row.host)}
                                  {':'}
                                  {ui.text(row.port)}
                                </code>
                              }
                              {
                                <div data-s-351e75741="" className="views-admin-proxies-view__panel-8">
                                  {
                                    <button
                                      {...ui.dom({
                                        'data-s-351e75741': '',
                                        type: 'button',
                                        className: 'views-admin-proxies-view__action',
                                        title: $.t('admin.proxies.copyProxyUrl'),
                                        onClick: ui.event(['stop'], () => {
                                          $.copyProxyUrl(row)
                                        }),
                                        onContextMenu: ui.event(['prevent'], () => {
                                          $.toggleCopyMenu(row.id)
                                        }),
                                      })}
                                    >
                                      {
                                        <Icon
                                          {...ui.props({ 'data-s-351e75741': '', name: 'copy', size: 'sm' })}
                                        />
                                      }
                                    </button>
                                  }
                                  {$.copyMenuProxyId === row.id ? (
                                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-9">
                                      {ui.list($.getCopyFormats(row), (fmt) => (
                                        <button
                                          key={fmt.label}
                                          {...ui.dom({
                                            'data-s-351e75741': '',
                                            className: 'views-admin-proxies-view__action-2',
                                            onClick: ui.event(['stop'], () => {
                                              $.copyFormat(fmt.value)
                                            }),
                                          })}
                                        >
                                          {
                                            <span
                                              data-s-351e75741=""
                                              className="views-admin-proxies-view__text-3"
                                            >
                                              {ui.text(fmt.label)}
                                            </span>
                                          }
                                        </button>
                                      ))}
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          ),
                          'cell-auth': ({ row }: any) =>
                            row.username || row.password ? (
                              <div data-s-351e75741="" className="views-admin-proxies-view__panel-7">
                                {
                                  <div data-s-351e75741="" className="views-admin-proxies-view__panel-10">
                                    {row.username ? (
                                      <span data-s-351e75741="" className="views-admin-proxies-view__text-4">
                                        {ui.text(row.username)}
                                      </span>
                                    ) : null}
                                    {row.password ? (
                                      <span data-s-351e75741="" className="views-admin-proxies-view__text-5">
                                        {ui.text($.visiblePasswordIds.has(row.id) ? row.password : '••••••')}
                                      </span>
                                    ) : null}
                                  </div>
                                }
                                {row.password ? (
                                  <button
                                    {...ui.dom({
                                      'data-s-351e75741': '',
                                      type: 'button',
                                      className: 'views-admin-proxies-view__action-3',
                                      onClick: ui.event(['stop'], () => {
                                        $.visiblePasswordIds.has(row.id)
                                          ? $.visiblePasswordIds.delete(row.id)
                                          : $.visiblePasswordIds.add(row.id)
                                      }),
                                    })}
                                  >
                                    {
                                      <Icon
                                        {...ui.props({
                                          'data-s-351e75741': '',
                                          name: $.visiblePasswordIds.has(row.id) ? 'eyeOff' : 'eye',
                                          size: 'sm',
                                        })}
                                      />
                                    }
                                  </button>
                                ) : null}
                              </div>
                            ) : (
                              <span data-s-351e75741="" className="views-admin-proxies-view__text-2">
                                {'-'}
                              </span>
                            ),
                          'cell-location': ({ row }: any) => (
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-11">
                              {row.country_code ? (
                                <img
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    src: $.flagUrl(row.country_code),
                                    alt: row.country || row.country_code,
                                    className: 'views-admin-proxies-view__image',
                                  })}
                                />
                              ) : null}
                              {$.formatLocation(row) ? (
                                <span data-s-351e75741="" className="views-admin-proxies-view__text-6">
                                  {ui.text($.formatLocation(row))}
                                </span>
                              ) : (
                                <span data-s-351e75741="" className="views-admin-proxies-view__text-2">
                                  {'-'}
                                </span>
                              )}
                            </div>
                          ),
                          'cell-account_count': ({ row, value }: any) =>
                            (value || 0) > 0 ? (
                              <LiquidButton
                                {...ui.props({
                                  'data-s-351e75741': '',
                                  variant: 'ghost',
                                  type: 'button',
                                  className: 'views-admin-proxies-view__action-4',
                                  onClick: () => {
                                    $.openAccountsModal(row)
                                  },
                                })}
                              >
                                {ui.text(
                                  $.t('admin.groups.accountsCount', {
                                    count: value || 0,
                                  }),
                                )}
                              </LiquidButton>
                            ) : (
                              <span data-s-351e75741="" className="views-admin-proxies-view__text-7">
                                {ui.text(
                                  $.t('admin.groups.accountsCount', {
                                    count: 0,
                                  }),
                                )}
                              </span>
                            ),
                          'cell-latency': ({ row }: any) => (
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-12">
                              {row.latency_status === 'failed' ? (
                                <span
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    className: 'badge badge-danger',
                                    title: row.latency_message || undefined,
                                  })}
                                >
                                  {ui.text($.t('admin.proxies.latencyFailed'))}
                                </span>
                              ) : typeof row.latency_ms === 'number' ? (
                                <span
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    className: [
                                      'badge',
                                      row.latency_ms < 200 ? 'badge-success' : 'badge-warning',
                                    ],
                                  })}
                                >
                                  {ui.text(row.latency_ms)}
                                  {'ms '}
                                </span>
                              ) : (
                                <span data-s-351e75741="" className="views-admin-proxies-view__text-2">
                                  {'-'}
                                </span>
                              )}
                              {typeof row.quality_checked === 'number' ? (
                                <div
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    className: 'views-admin-proxies-view__panel-13',
                                    title: row.quality_summary || undefined,
                                  })}
                                >
                                  {
                                    <span data-s-351e75741="">
                                      {ui.text(
                                        $.t('admin.proxies.qualityInline', {
                                          grade: row.quality_grade || '-',
                                          score: row.quality_score ?? '-',
                                        }),
                                      )}
                                    </span>
                                  }
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-351e75741': '',
                                        className: ['badge', $.qualityOverallClass(row.quality_status)],
                                      })}
                                    >
                                      {ui.text($.qualityOverallLabel(row.quality_status))}
                                    </span>
                                  }
                                </div>
                              ) : null}
                            </div>
                          ),
                          'cell-expiry': ({ row }: any) =>
                            !row.expires_at ? (
                              <span data-s-351e75741="" className="views-admin-proxies-view__text-2">
                                {ui.text($.t('admin.proxies.neverExpires'))}
                              </span>
                            ) : (
                              <div data-s-351e75741="" className="views-admin-proxies-view__panel-10">
                                {
                                  <span data-s-351e75741="" className="views-admin-proxies-view__text-4">
                                    {ui.text($.formatDateTime(row.expires_at))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      'data-s-351e75741': '',
                                      className: $.expiryBadgeClass(row),
                                    })}
                                  >
                                    {ui.text($.expiryLabel(row))}
                                  </span>
                                }
                              </div>
                            ),
                          'cell-created_at': ({ row }: any) => (
                            <span data-s-351e75741="" className="views-admin-proxies-view__text-8">
                              {ui.text($.formatDateTime(row.created_at))}
                            </span>
                          ),
                          'cell-status': ({ value }: any) => (
                            <span
                              {...ui.dom({
                                'data-s-351e75741': '',
                                className: [
                                  'badge',
                                  value === 'active'
                                    ? 'badge-success'
                                    : value === 'expired'
                                      ? 'badge-danger'
                                      : 'badge-danger',
                                ],
                              })}
                            >
                              {ui.text($.t('admin.accounts.status.' + value))}
                            </span>
                          ),
                          'cell-actions': ({ row }: any) => (
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-14">
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    'aria-busy': $.testingProxyIds.has(row.id),
                                    onClick: () => {
                                      $.handleTestConnection(row)
                                    },
                                    disabled: $.testingProxyIds.has(row.id),
                                    className: 'views-admin-proxies-view__action-5',
                                  })}
                                >
                                  {$.testingProxyIds.has(row.id) ? (
                                    <LoadingSpinner
                                      {...ui.props({
                                        'data-s-351e75741': '',
                                        size: 'sm',
                                        color: 'inherit',
                                        decorative: true,
                                      })}
                                    />
                                  ) : (
                                    <Icon
                                      {...ui.props({
                                        'data-s-351e75741': '',
                                        name: 'checkCircle',
                                        size: 'sm',
                                      })}
                                    />
                                  )}
                                  {
                                    <span data-s-351e75741="" className="views-admin-proxies-view__code">
                                      {ui.text($.t('admin.proxies.testConnection'))}
                                    </span>
                                  }
                                </button>
                              }
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-351e75741': '',
                                    'aria-busy': $.qualityCheckingProxyIds.has(row.id),
                                    onClick: () => {
                                      $.handleQualityCheck(row)
                                    },
                                    disabled: $.qualityCheckingProxyIds.has(row.id),
                                    className: 'views-admin-proxies-view__action-6',
                                  })}
                                >
                                  {$.qualityCheckingProxyIds.has(row.id) ? (
                                    <LoadingSpinner
                                      {...ui.props({
                                        'data-s-351e75741': '',
                                        size: 'sm',
                                        color: 'inherit',
                                        decorative: true,
                                      })}
                                    />
                                  ) : (
                                    <Icon
                                      {...ui.props({ 'data-s-351e75741': '', name: 'shield', size: 'sm' })}
                                    />
                                  )}
                                  {
                                    <span data-s-351e75741="" className="views-admin-proxies-view__code">
                                      {ui.text($.t('admin.proxies.qualityCheck'))}
                                    </span>
                                  }
                                </button>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-351e75741': '',
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.handleEdit(row)
                                    },
                                    className: 'views-admin-proxies-view__action-7',
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-351e75741': '', name: 'edit', size: 'sm' })}
                                    />
                                  }
                                  {
                                    <span data-s-351e75741="" className="views-admin-proxies-view__code">
                                      {ui.text($.t('common.edit'))}
                                    </span>
                                  }
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-351e75741': '',
                                    variant: 'ghost',
                                    onClick: () => {
                                      $.handleDelete(row)
                                    },
                                    className: 'views-admin-proxies-view__action-8',
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-351e75741': '', name: 'trash', size: 'sm' })}
                                    />
                                  }
                                  {
                                    <span data-s-351e75741="" className="views-admin-proxies-view__code">
                                      {ui.text($.t('common.delete'))}
                                    </span>
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ),
                          empty: () => (
                            <EmptyState
                              {...ui.props({
                                'data-s-351e75741': '',
                                title: $.t('admin.proxies.noProxiesYet'),
                                description: $.t('admin.proxies.createFirstProxy'),
                                actionText: $.t('admin.proxies.createProxy'),
                                onAction: () => {
                                  $.showCreateModal = true
                                },
                              })}
                            />
                          ),
                        },
                      })}
                    />
                  }
                </div>
              ),
              pagination: () =>
                $.pagination.total > 0 ? (
                  <Pagination
                    {...ui.props({
                      'data-s-351e75741': '',
                      page: $.pagination.page,
                      total: $.pagination.total,
                      pageSize: $.pagination.page_size,
                      onUpdatePage: $.handlePageChange,
                      onUpdatePageSize: $.handlePageSizeChange,
                    })}
                  />
                ) : null,
            },
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showCreateModal,
            title: $.t('admin.proxies.createProxy'),
            width: 'normal',
            onClose: $.closeCreateModal,
            slots: {
              footer: () => (
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-21">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'outline',
                        onClick: $.closeCreateModal,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {$.createMode === 'standard' ? (
                    <button
                      {...ui.dom({
                        'data-s-351e75741': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'create-proxy-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-351e75741': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.proxies.creating'),
                          })}
                        >
                          {ui.text($.t('common.create'))}
                        </LoadingButtonContent>
                      }
                    </button>
                  ) : (
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        'aria-busy': $.submitting,
                        onClick: $.handleBatchCreate,
                        type: 'button',
                        disabled: $.submitting || $.batchParseResult.valid === 0,
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-351e75741': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.proxies.importing'),
                          })}
                        >
                          {ui.text(
                            $.t('admin.proxies.importProxies', {
                              count: $.batchParseResult.valid,
                            }),
                          )}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  )}
                </div>
              ),
            },
          })}
        >
          {
            <div data-s-351e75741="" className="views-admin-proxies-view__panel-15">
              {
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-16">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.createMode = 'standard'
                        },
                        className: [
                          'views-admin-proxies-view__action-10',
                          $.createMode === 'standard'
                            ? 'views-admin-proxies-view__action-11'
                            : 'views-admin-proxies-view__action-12',
                        ],
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-351e75741': '',
                            name: 'plus',
                            size: 'sm',
                            className: 'views-admin-proxies-view__icon-4',
                          })}
                        />
                      }{' '}
                      {ui.text($.t('admin.proxies.standardAdd'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.createMode = 'batch'
                        },
                        className: [
                          'views-admin-proxies-view__action-10',
                          $.createMode === 'batch'
                            ? 'views-admin-proxies-view__action-11'
                            : 'views-admin-proxies-view__action-12',
                        ],
                      })}
                    >
                      {
                        <svg
                          {...ui.dom({
                            'data-s-351e75741': '',
                            className: 'views-admin-proxies-view__icon-5',
                            fill: 'none',
                            viewBox: '0 0 24 24',
                            stroke: 'currentColor',
                            strokeWidth: '1.5',
                          })}
                        >
                          {
                            <path
                              data-s-351e75741=""
                              strokeLinecap="round"
                              strokeLinejoin="round"
                              d="M3.75 12h16.5m-16.5 3.75h16.5M3.75 19.5h16.5M5.625 4.5h12.75a1.875 1.875 0 010 3.75H5.625a1.875 1.875 0 010-3.75z"
                            />
                          }
                        </svg>
                      }{' '}
                      {ui.text($.t('admin.proxies.batchAdd'))}
                    </LiquidButton>
                  }
                </div>
              }
              {<ProxyAdBanner {...ui.props({ 'data-s-351e75741': '' })} />}
            </div>
          }
          {$.createMode === 'standard' ? (
            <form
              {...ui.dom({
                'data-s-351e75741': '',
                id: 'create-proxy-form',
                onSubmit: ui.event(['prevent'], $.handleCreateProxy),
                className: 'views-admin-proxies-view__form',
              })}
            >
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.name'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-351e75741': '',
                          type: 'text',
                          required: true,
                          className: 'input',
                          placeholder: $.t('admin.proxies.enterProxyName'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.createForm.name,
                          ($next: any) => {
                            $.createForm.name = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.protocol'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: $.protocolSelectOptions,
                        modelValue: $.createForm.protocol,
                        onUpdateModelValue: ($next: any) => {
                          $.createForm.protocol = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-17">
                  {
                    <div data-s-351e75741="">
                      {
                        <label data-s-351e75741="" className="input-label">
                          {ui.text($.t('admin.proxies.host'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-351e75741': '',
                              type: 'text',
                              required: true,
                              placeholder: $.t('admin.proxies.form.hostPlaceholder'),
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'text',
                              $.createForm.host,
                              ($next: any) => {
                                $.createForm.host = $next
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
                    <div data-s-351e75741="">
                      {
                        <label data-s-351e75741="" className="input-label">
                          {ui.text($.t('admin.proxies.port'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-351e75741': '',
                              type: 'number',
                              required: true,
                              min: '1',
                              max: '65535',
                              placeholder: $.t('admin.proxies.form.portPlaceholder'),
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.createForm.port,
                              ($next: any) => {
                                $.createForm.port = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.username'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-351e75741': '',
                          type: 'text',
                          className: 'input',
                          placeholder: $.t('admin.proxies.optionalAuth'),
                        },
                        ui.control(
                          'input',
                          'text',
                          $.createForm.username,
                          ($next: any) => {
                            $.createForm.username = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.password'))}
                    </label>
                  }
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-8">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-351e75741': '',
                              type: $.createPasswordVisible ? 'text' : 'password',
                              className: 'views-admin-proxies-view__field-3 input',
                              placeholder: $.t('admin.proxies.optionalAuth'),
                            },
                            ui.control(
                              'input',
                              $.createPasswordVisible ? 'text' : 'password',
                              $.createForm.password,
                              ($next: any) => {
                                $.createForm.password = $next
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
                            'data-s-351e75741': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'views-admin-proxies-view__action-9',
                            onClick: () => {
                              $.createPasswordVisible = !$.createPasswordVisible
                            },
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: $.createPasswordVisible ? 'eyeOff' : 'eye',
                                size: 'md',
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.expiresAt'))}
                    </label>
                  }
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-18">
                      {ui.list($.EXPIRY_PRESETS, (d) => (
                        <LiquidButton
                          key={d}
                          {...ui.props({
                            'data-s-351e75741': '',
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'btn btn-sm',
                              $.createForm.expires_at === $.addDaysToBase('', d)
                                ? 'btn-primary'
                                : 'btn-secondary',
                            ],
                            onClick: () => {
                              $.createExpiresDays = d
                            },
                          })}
                        >
                          {ui.text(
                            $.t('admin.proxies.nDays', {
                              days: d,
                            }),
                          )}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-351e75741': '',
                          type: 'number',
                          min: '0',
                          className: 'views-admin-proxies-view__field-4 input',
                          placeholder: $.t('admin.proxies.expiryDaysPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'number',
                          $.createExpiresDays,
                          ($next: any) => {
                            $.createExpiresDays = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        'data-s-351e75741': '',
                        type: 'date',
                        max: '9999-12-31',
                        className: 'input',
                        modelValue: $.createForm.expires_at,
                        onUpdateModelValue: ($next: any) => {
                          $.createForm.expires_at = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.fallbackMode'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: [
                          {
                            label: $.t('admin.proxies.fallbackNone'),
                            value: 'none',
                          },
                          {
                            label: $.t('admin.proxies.fallbackProxy'),
                            value: 'proxy',
                          },
                          {
                            label: $.t('admin.proxies.fallbackDirect'),
                            value: 'direct',
                          },
                        ],
                        modelValue: $.createForm.fallback_mode,
                        onUpdateModelValue: ($next: any) => {
                          $.createForm.fallback_mode = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {$.createForm.fallback_mode === 'proxy' ? (
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.backupProxy'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: $.backupProxyOptions(),
                        modelValue: $.createForm.backup_proxy_id,
                        onUpdateModelValue: ($next: any) => {
                          $.createForm.backup_proxy_id = $next
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
            </form>
          ) : (
            <div data-s-351e75741="" className="views-admin-proxies-view__form">
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.batchInput'))}
                    </label>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        {
                          'data-s-351e75741': '',
                          rows: '10',
                          className: 'views-admin-proxies-view__field-5 input',
                          placeholder: $.t('admin.proxies.batchInputPlaceholder'),
                          onInput: $.parseBatchInput,
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.batchInput,
                          ($next: any) => {
                            $.batchInput = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-351e75741="" className="views-admin-proxies-view__description input-hint">
                      {ui.text($.t('admin.proxies.batchInputHint'))}
                    </p>
                  }
                </div>
              }
              {$.batchParseResult.total > 0 ? (
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-19">
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-20">
                      {
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: 'checkCircle',
                                size: 'sm',
                                strokeWidth: 2,
                                className: 'views-admin-proxies-view__icon-6',
                              })}
                            />
                          }
                          {
                            <span data-s-351e75741="" className="views-admin-proxies-view__text-9">
                              {ui.text(
                                $.t('admin.proxies.parsedCount', {
                                  count: $.batchParseResult.valid,
                                }),
                              )}
                            </span>
                          }
                        </div>
                      }
                      {$.batchParseResult.invalid > 0 ? (
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-7">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: 'exclamationCircle',
                                size: 'sm',
                                strokeWidth: 2,
                                className: 'views-admin-proxies-view__icon-7',
                              })}
                            />
                          }
                          {
                            <span data-s-351e75741="" className="views-admin-proxies-view__text-10">
                              {ui.text(
                                $.t('admin.proxies.invalidCount', {
                                  count: $.batchParseResult.invalid,
                                }),
                              )}
                            </span>
                          }
                        </div>
                      ) : null}
                      {$.batchParseResult.duplicate > 0 ? (
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-7">
                          {
                            <svg
                              {...ui.dom({
                                'data-s-351e75741': '',
                                className: 'views-admin-proxies-view__icon-8',
                                fill: 'none',
                                viewBox: '0 0 24 24',
                                stroke: 'currentColor',
                                strokeWidth: '2',
                              })}
                            >
                              {
                                <path
                                  data-s-351e75741=""
                                  strokeLinecap="round"
                                  strokeLinejoin="round"
                                  d="M15.75 17.25v3.375c0 .621-.504 1.125-1.125 1.125h-9.75a1.125 1.125 0 01-1.125-1.125V7.875c0-.621.504-1.125 1.125-1.125H6.75a9.06 9.06 0 011.5.124m7.5 10.376h3.375c.621 0 1.125-.504 1.125-1.125V11.25c0-4.46-3.243-8.161-7.5-8.876a9.06 9.06 0 00-1.5-.124H9.375c-.621 0-1.125.504-1.125 1.125v3.5m7.5 10.375H9.375a1.125 1.125 0 01-1.125-1.125v-9.25m12 6.625v-1.875a3.375 3.375 0 00-3.375-3.375h-1.5a1.125 1.125 0 01-1.125-1.125v-1.5a3.375 3.375 0 00-3.375-3.375H9.75"
                                />
                              }
                            </svg>
                          }
                          {
                            <span data-s-351e75741="" className="views-admin-proxies-view__text-11">
                              {ui.text(
                                $.t('admin.proxies.duplicateCount', {
                                  count: $.batchParseResult.duplicate,
                                }),
                              )}
                            </span>
                          }
                        </div>
                      ) : null}
                    </div>
                  }
                </div>
              ) : null}
            </div>
          )}
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showEditModal,
            title: $.t('admin.proxies.editProxy'),
            width: 'normal',
            onClose: $.closeEditModal,
            slots: {
              footer: () => (
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-21">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'outline',
                        onClick: $.closeEditModal,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {$.editingProxy ? (
                    <button
                      {...ui.dom({
                        'data-s-351e75741': '',
                        'aria-busy': $.submitting,
                        type: 'submit',
                        form: 'edit-proxy-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-351e75741': '',
                            loading: $.submitting,
                            loadingText: $.t('admin.proxies.updating'),
                          })}
                        >
                          {ui.text($.t('common.update'))}
                        </LoadingButtonContent>
                      }
                    </button>
                  ) : null}
                </div>
              ),
            },
          })}
        >
          {$.editingProxy ? (
            <form
              {...ui.dom({
                'data-s-351e75741': '',
                id: 'edit-proxy-form',
                onSubmit: ui.event(['prevent'], $.handleUpdateProxy),
                className: 'views-admin-proxies-view__form',
              })}
            >
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.name'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-351e75741': '', type: 'text', required: true, className: 'input' },
                        ui.control(
                          'input',
                          'text',
                          $.editForm.name,
                          ($next: any) => {
                            $.editForm.name = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.protocol'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: $.protocolSelectOptions,
                        modelValue: $.editForm.protocol,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.protocol = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-17">
                  {
                    <div data-s-351e75741="">
                      {
                        <label data-s-351e75741="" className="input-label">
                          {ui.text($.t('admin.proxies.host'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            { 'data-s-351e75741': '', type: 'text', required: true, className: 'input' },
                            ui.control(
                              'input',
                              'text',
                              $.editForm.host,
                              ($next: any) => {
                                $.editForm.host = $next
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
                    <div data-s-351e75741="">
                      {
                        <label data-s-351e75741="" className="input-label">
                          {ui.text($.t('admin.proxies.port'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-351e75741': '',
                              type: 'number',
                              required: true,
                              min: '1',
                              max: '65535',
                              className: 'input',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.editForm.port,
                              ($next: any) => {
                                $.editForm.port = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.username'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-351e75741': '', type: 'text', className: 'input' },
                        ui.control(
                          'input',
                          'text',
                          $.editForm.username,
                          ($next: any) => {
                            $.editForm.username = $next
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
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.password'))}
                    </label>
                  }
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-8">
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-351e75741': '',
                              type: $.editPasswordVisible ? 'text' : 'password',
                              placeholder: $.t('admin.proxies.leaveEmptyToKeep'),
                              className: 'views-admin-proxies-view__field-3 input',
                              onInput: () => {
                                $.editPasswordDirty = true
                              },
                            },
                            ui.control(
                              'input',
                              $.editPasswordVisible ? 'text' : 'password',
                              $.editForm.password,
                              ($next: any) => {
                                $.editForm.password = $next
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
                            'data-s-351e75741': '',
                            variant: 'ghost',
                            type: 'button',
                            className: 'views-admin-proxies-view__action-9',
                            onClick: () => {
                              $.editPasswordVisible = !$.editPasswordVisible
                            },
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-351e75741': '',
                                name: $.editPasswordVisible ? 'eyeOff' : 'eye',
                                size: 'md',
                              })}
                            />
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.status'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: $.editStatusOptions,
                        modelValue: $.editForm.status,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.status = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.expiresAt'))}
                    </label>
                  }
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-18">
                      {ui.list($.EXPIRY_PRESETS, (d) => (
                        <LiquidButton
                          key={d}
                          {...ui.props({
                            'data-s-351e75741': '',
                            variant: 'ghost',
                            type: 'button',
                            className: [
                              'btn btn-sm',
                              $.editForm.expires_at === $.addDaysToBase($.editBaseDate, d)
                                ? 'btn-primary'
                                : 'btn-secondary',
                            ],
                            onClick: () => {
                              $.editExpiresDays = d
                            },
                          })}
                        >
                          {ui.text(
                            $.t('admin.proxies.nDays', {
                              days: d,
                            }),
                          )}
                        </LiquidButton>
                      ))}
                    </div>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-351e75741': '',
                          type: 'number',
                          min: '0',
                          className: 'views-admin-proxies-view__field-4 input',
                          placeholder: $.t('admin.proxies.expiryDaysPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'number',
                          $.editExpiresDays,
                          ($next: any) => {
                            $.editExpiresDays = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <DateTimePicker
                      {...ui.props({
                        'data-s-351e75741': '',
                        type: 'date',
                        max: '9999-12-31',
                        className: 'input',
                        modelValue: $.editForm.expires_at,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.expires_at = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.fallbackMode'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: [
                          {
                            label: $.t('admin.proxies.fallbackNone'),
                            value: 'none',
                          },
                          {
                            label: $.t('admin.proxies.fallbackProxy'),
                            value: 'proxy',
                          },
                          {
                            label: $.t('admin.proxies.fallbackDirect'),
                            value: 'direct',
                          },
                        ],
                        modelValue: $.editForm.fallback_mode,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.fallback_mode = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {$.editForm.fallback_mode === 'proxy' ? (
                <div data-s-351e75741="">
                  {
                    <label data-s-351e75741="" className="input-label">
                      {ui.text($.t('admin.proxies.backupProxy'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-351e75741': '',
                        options: $.backupProxyOptions($.editingProxy?.id),
                        modelValue: $.editForm.backup_proxy_id,
                        onUpdateModelValue: ($next: any) => {
                          $.editForm.backup_proxy_id = $next
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
            </form>
          ) : null}
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showDeleteDialog,
            title: $.t('admin.proxies.deleteProxy'),
            message: $.t('admin.proxies.deleteConfirm', {
              name: $.deletingProxy?.name,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showBatchDeleteDialog,
            title: $.t('admin.proxies.batchDelete'),
            message: $.t('admin.proxies.batchDeleteConfirm', {
              count: $.selectedCount,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmBatchDelete,
            onCancel: () => {
              $.showBatchDeleteDialog = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showExportDataDialog,
            title: $.t('admin.proxies.dataExport'),
            message: $.t('admin.proxies.dataExportConfirmMessage'),
            confirmText: $.t('admin.proxies.dataExportConfirm'),
            cancelText: $.t('common.cancel'),
            onConfirm: $.handleExportData,
            onCancel: () => {
              $.showExportDataDialog = false
            },
          })}
        />
      }
      {
        <TotpStepUpDialog
          {...ui.props({
            'data-s-351e75741': '',
            className: 'proxy-export-step-up',
            controller: $.exportStepUp,
          })}
        />
      }
      {
        <ImportDataModal
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showImportData,
            onClose: () => {
              $.showImportData = false
            },
            onImported: $.handleDataImported,
          })}
        />
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showQualityReportDialog,
            title: $.t('admin.proxies.qualityReportTitle'),
            width: 'normal',
            onClose: $.closeQualityReportDialog,
            slots: {
              footer: () => (
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-32">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'outline',
                        onClick: $.closeQualityReportDialog,
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.close'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {$.qualityReport ? (
            <div data-s-351e75741="" className="views-admin-proxies-view__panel-22">
              {
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-23">
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-24">
                      {
                        <div data-s-351e75741="">
                          {
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-25">
                              {ui.text($.qualityReportProxy?.name || '-')}
                            </div>
                          }
                          {
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-26">
                              {ui.text($.qualityReport.summary)}
                            </div>
                          }
                        </div>
                      }
                      {
                        <div data-s-351e75741="" className="views-admin-proxies-view__panel-27">
                          {
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-28">
                              {ui.text($.qualityReport.score)}
                            </div>
                          }
                          {
                            <div data-s-351e75741="" className="views-admin-proxies-view__panel-29">
                              {ui.text(
                                $.t('admin.proxies.qualityGrade', {
                                  grade: $.qualityReport.grade,
                                }),
                              )}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-351e75741="" className="views-admin-proxies-view__panel-30">
                      {
                        <div data-s-351e75741="">
                          {ui.text($.t('admin.proxies.qualityExitIP'))}
                          {': '}
                          {ui.text($.qualityReport.exit_ip || '-')}
                        </div>
                      }
                      {
                        <div data-s-351e75741="">
                          {ui.text($.t('admin.proxies.qualityCountry'))}
                          {': '}
                          {ui.text($.qualityReport.country || '-')}
                        </div>
                      }
                      {
                        <div data-s-351e75741="">
                          {ui.text($.t('admin.proxies.qualityBaseLatency'))}
                          {': '}
                          {ui.text(
                            typeof $.qualityReport.base_latency_ms === 'number'
                              ? `${$.qualityReport.base_latency_ms}ms`
                              : '-',
                          )}
                        </div>
                      }
                      {
                        <div data-s-351e75741="">
                          {ui.text($.t('admin.proxies.qualityCheckedAt'))}
                          {': '}
                          {ui.text($.formatDateValue($.qualityReport.checked_at * 1000))}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-31">
                  {
                    <table data-s-351e75741="" className="views-admin-proxies-view__table">
                      {
                        <thead data-s-351e75741="" className="views-admin-proxies-view__header">
                          {
                            <tr data-s-351e75741="">
                              {
                                <th data-s-351e75741="" className="views-admin-proxies-view__heading">
                                  {ui.text($.t('admin.proxies.qualityTableTarget'))}
                                </th>
                              }
                              {
                                <th data-s-351e75741="" className="views-admin-proxies-view__heading">
                                  {ui.text($.t('admin.proxies.qualityTableStatus'))}
                                </th>
                              }
                              {
                                <th data-s-351e75741="" className="views-admin-proxies-view__heading">
                                  {'HTTP'}
                                </th>
                              }
                              {
                                <th data-s-351e75741="" className="views-admin-proxies-view__heading">
                                  {ui.text($.t('admin.proxies.qualityTableLatency'))}
                                </th>
                              }
                              {
                                <th data-s-351e75741="" className="views-admin-proxies-view__heading-2">
                                  {ui.text($.t('admin.proxies.qualityTableMessage'))}
                                </th>
                              }
                            </tr>
                          }
                        </thead>
                      }
                      {
                        <tbody data-s-351e75741="" className="views-admin-proxies-view__body">
                          {ui.list($.qualityReport.items, (item) => (
                            <tr key={item.target} data-s-351e75741="">
                              {
                                <td data-s-351e75741="" className="views-admin-proxies-view__cell">
                                  {ui.text($.qualityTargetLabel(item.target))}
                                </td>
                              }
                              {
                                <td data-s-351e75741="" className="views-admin-proxies-view__cell-2">
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-351e75741': '',
                                        className: [
                                          'views-admin-proxies-view__text-12 badge',
                                          $.qualityStatusClass(item.status),
                                        ],
                                      })}
                                    >
                                      {ui.text($.qualityStatusLabel(item.status))}
                                    </span>
                                  }
                                </td>
                              }
                              {
                                <td data-s-351e75741="" className="views-admin-proxies-view__cell-3">
                                  {ui.text(item.http_status ?? '-')}
                                </td>
                              }
                              {
                                <td data-s-351e75741="" className="views-admin-proxies-view__cell-3">
                                  {ui.text(
                                    typeof item.latency_ms === 'number' ? `${item.latency_ms}ms` : '-',
                                  )}
                                </td>
                              }
                              {
                                <td data-s-351e75741="" className="views-admin-proxies-view__cell-4">
                                  {<span data-s-351e75741="">{ui.text(item.message || '-')}</span>}
                                  {item.cf_ray ? (
                                    <span data-s-351e75741="" className="views-admin-proxies-view__text-13">
                                      {'(cf-ray: '}
                                      {ui.text(item.cf_ray)}
                                      {')'}
                                    </span>
                                  ) : null}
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
          ) : null}
        </BaseDialog>
      }
      {
        <BaseDialog
          {...ui.props({
            'data-s-351e75741': '',
            show: $.showAccountsModal,
            title: $.t('admin.proxies.accountsTitle', {
              name: $.accountsProxy?.name || '',
            }),
            width: 'normal',
            onClose: $.closeAccountsModal,
            slots: {
              footer: () => (
                <div data-s-351e75741="" className="views-admin-proxies-view__panel-32">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-351e75741': '',
                        variant: 'outline',
                        onClick: $.closeAccountsModal,
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.close'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {$.accountsLoading ? (
            <div data-s-351e75741="" className="views-admin-proxies-view__panel-33">
              {
                <Icon
                  {...ui.props({
                    'data-s-351e75741': '',
                    name: 'refresh',
                    size: 'md',
                    className: 'views-admin-proxies-view__icon-10',
                  })}
                />
              }{' '}
              {ui.text($.t('common.loading'))}
            </div>
          ) : $.proxyAccounts.length === 0 ? (
            <div data-s-351e75741="" className="views-admin-proxies-view__panel-34">
              {ui.text($.t('admin.proxies.accountsEmpty'))}
            </div>
          ) : (
            <div data-s-351e75741="" className="views-admin-proxies-view__panel-35">
              {
                <table data-s-351e75741="" className="views-admin-proxies-view__table">
                  {
                    <thead data-s-351e75741="" className="views-admin-proxies-view__header">
                      {
                        <tr data-s-351e75741="">
                          {
                            <th data-s-351e75741="" className="views-admin-proxies-view__heading-3">
                              {ui.text($.t('admin.proxies.accountName'))}
                            </th>
                          }
                          {
                            <th data-s-351e75741="" className="views-admin-proxies-view__heading-3">
                              {ui.text($.t('admin.accounts.columns.platformType'))}
                            </th>
                          }
                          {
                            <th data-s-351e75741="" className="views-admin-proxies-view__heading-3">
                              {ui.text($.t('admin.proxies.accountNotes'))}
                            </th>
                          }
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody data-s-351e75741="" className="views-admin-proxies-view__body">
                      {ui.list($.proxyAccounts, (account) => (
                        <tr key={account.id} data-s-351e75741="">
                          {
                            <td data-s-351e75741="" className="views-admin-proxies-view__cell-5">
                              {ui.text(account.name)}
                            </td>
                          }
                          {
                            <td data-s-351e75741="" className="views-admin-proxies-view__cell-6">
                              {
                                <PlatformTypeBadge
                                  {...ui.props({
                                    'data-s-351e75741': '',
                                    platform: account.platform,
                                    type: account.type,
                                  })}
                                />
                              }
                            </td>
                          }
                          {
                            <td data-s-351e75741="" className="views-admin-proxies-view__cell-7">
                              {ui.text(account.notes || '-')}
                            </td>
                          }
                        </tr>
                      ))}
                    </tbody>
                  }
                </table>
              }
            </div>
          )}
        </BaseDialog>
      }
    </AppLayout>
  )
})
