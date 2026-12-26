import type { GatewayRules } from '@/api/admin/gateway'
import { applySectionResponse, pickSectionPayload, type SettingsSection } from './settings/sectionFields'
import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidCard, LiquidLabel, LiquidSwitch, LiquidInput, LiquidTextarea, LiquidCheckboxField } from '@/components/liquid'
import RegistrationEmailBlacklistEditor from '@/components/admin/settings/RegistrationEmailBlacklistEditor'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import LoadingState from '@/components/common/LoadingState'
import { ref, reactive, computed, onMounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute } from '@/router/navigation'
import { adminAPI } from '@/api'
import {
  appendAuthSourceDefaultsToUpdateRequest,
  buildAuthSourceDefaultsState,
  normalizePlatformQuotasMap,
  sanitizePlatformQuotasMap,
} from '@/api/admin/settings'
import type {
  AuthSourceDefaultsState,
  AuthSourceType,
  SystemSettings,
  UpdateSettingsRequest,
  DefaultPlatformQuotasMap,
} from '@/api/admin/settings'
import type { NotifyEmailEntry } from '@/types'
import type { ProviderInstance, RechargeBonusTier } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import PaymentProviderList from '@/components/payment/PaymentProviderList'
import PaymentProviderDialog from '@/components/payment/PaymentProviderDialog'
import Toggle from '@/components/common/Toggle'
import ImageUpload from '@/components/common/ImageUpload'
import BackupSettings from '@/views/admin/BackupView'
import EmailTemplateEditor from '@/views/admin/settings/EmailTemplateEditor'
import { useClipboard } from '@/composables/useClipboard'
import { useStepUp, isStepUpCancelled, isStepUpBlocked, stepUpBlockReason } from '@/composables/useStepUp'
import AdminAccessKeysSettings from '@/components/admin/settings/AdminAccessKeysSettings'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { extractApiErrorMessage, extractI18nErrorMessage } from '@/utils/apiError'
import PlatformSettings from '@/views/admin/settings/PlatformSettings'
import { useAppStore } from '@/stores'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import { normalizeVisibleMethod } from '@/components/payment/paymentFlow'
import {
  isRegistrationEmailSuffixDomainValid,
  normalizeRegistrationEmailSuffixDomain,
  normalizeRegistrationEmailSuffixDomains,
  parseRegistrationEmailSuffixWhitelistInput,
} from '@/utils/registrationEmailPolicy'
import './SettingsView.css'

import * as ui from '@/ui/view'

export default ui.view('SettingsView', [], [], [], (ctx) => {
  const { t, locale } = useI18n()
  const appStore = useAppStore()
  // 关闭 step-up 开关是敏感操作：后端返回 STEP_UP_REQUIRED 时弹 TOTP 码重试
  const settingsStepUp = useStepUp()
  const adminSettingsStore = useAdminSettingsStore()
  const isZhLocale = computed(() => locale.value.startsWith('zh'))

  function localText(zh: string, en: string): string {
    return isZhLocale.value ? zh : en
  }

  const paymentGuideHref = computed(() =>
    locale.value.startsWith('zh')
      ? 'https://github.com/AsukaCC/EasySub2api/blob/main/docs/PAYMENT_CN.md'
      : 'https://github.com/AsukaCC/EasySub2api/blob/main/docs/PAYMENT.md',
  )

  const paymentMethodsHref = computed(() =>
    locale.value.startsWith('zh')
      ? 'https://github.com/AsukaCC/EasySub2api/blob/main/docs/PAYMENT_CN.md#支持的支付方式'
      : 'https://github.com/AsukaCC/EasySub2api/blob/main/docs/PAYMENT.md#supported-payment-methods',
  )

  type SettingsTab =
    'general' | 'security' | 'users' | 'payment' | 'email' | 'backup'

  const route = useRoute()
  const settingsSectionTabs: Record<SettingsSection, SettingsTab[]> = {
    platform: ['general'],
    access: ['security', 'users'],
    payment: ['payment'],
    operations: ['email', 'backup'],
  }
  const settingsSection = computed<SettingsSection>(() => {
    const raw = route.meta.settingsSection as string | undefined
    return raw && raw in settingsSectionTabs ? (raw as SettingsSection) : 'platform'
  })
  const visibleSettingsTabs = computed(() => settingsSectionTabs[settingsSection.value])
  const sectionTopics: Partial<Record<SettingsSection, string[]>> = {
    platform: ['site', 'layout'],
    access: ['registration', 'login', 'defaults', 'keys'],
    payment: ['channels', 'rates', 'orders', 'display'],
    operations: ['mail', 'notices', 'backup'],
  }
  const topics = computed(() => sectionTopics[settingsSection.value] ?? [])
  const activeTopic = ref('')
  watch(
    settingsSection,
    () => {
      activeTopic.value = topics.value[0] ?? ''
    },
    { immediate: true },
  )
  const hasSectionSave = computed(() => visibleSettingsTabs.value.some((tab) => tab !== 'backup'))

  function isTabVisible(tab: SettingsTab): boolean {
    return visibleSettingsTabs.value.includes(tab)
  }

  const { copyToClipboard } = useClipboard()

  const loading = ref(true)
  const loadFailed = ref(false)
  const saving = ref(false)
  const lastSavedSection = ref<SettingsSection | null>(null)
  const testingSmtp = ref(false)
  const sendingTestEmail = ref(false)
  const smtpPasswordManuallyEdited = ref(false)
  const testEmailAddress = ref('')
  const registrationEmailSuffixWhitelistTags = ref<string[]>([])
  const registrationEmailSuffixWhitelistDraft = ref('')
  const forwardedClientIpHeaderDraft = ref('')
  const tablePageSizeOptionsInput = ref('10, 20, 50, 100')

  // Admin API Key 状态
  const adminApiKeyLoading = ref(true)
  const adminApiKeyExists = ref(false)
  const adminApiKeyMasked = ref('')
  const adminApiKeyOperating = ref(false)
  const newAdminApiKey = ref('')

  // Panel API Rate Limit 状态
  const panelRateLimitLoading = ref(true)
  const panelRateLimitSaving = ref(false)
  const panelRateLimitForm = reactive({
    enabled: true,
    user_rpm: 240,
    heavy_rpm: 60,
    exempt_admin: true,
    public_ip_rpm: 300,
  })

  const tablePageSizeMin = 5
  const tablePageSizeMax = 1000
  const tablePageSizeDefault = 20

  interface EditableRechargeBonusTier {
    threshold_cny: string
    bonus_percent: string
  }

  type SettingsForm = Omit<
    SystemSettings,
    | keyof GatewayRules
    | 'openai_gateway_policy'
    | 'payment_enabled'
    | 'payment_user_visible'
    | 'support_tickets_enabled'
    | 'support_tickets_user_visible'
    | 'support_ticket_account_enabled'
    | 'support_ticket_refund_enabled'
    | 'affiliate_user_visible'
    | 'affiliate_rebate_rate'
    | 'affiliate_rebate_recipient'
    | 'affiliate_rebate_freeze_hours'
    | 'affiliate_rebate_per_invitee_cap'
    | 'affiliate_inviter_binding_reward_points'
    | 'affiliate_invitee_binding_reward_points'
    | 'risk_control_enabled'
    | 'ops_monitoring_enabled'
    | 'ops_realtime_monitoring_enabled'
    | 'ops_query_mode_default'
    | 'ops_metrics_interval_seconds'
    | 'payment_balance_recharge_multiplier'
    | 'bonus_balance_default_validity_days'
    | 'available_channels_enabled'
    | 'available_channels_user_visible'
    | 'cyber_session_block_enabled'
    | 'cyber_session_block_ttl_seconds'
    | 'custom_menu_items'
    | 'payment_recharge_bonus_tiers'
  > & {
    /** Form always binds a concrete boolean (SystemSettings marks this optional). */
    smtp_password: string
    turnstile_secret_key: string
    tencent_captcha_app_secret_key: string
    tencent_captcha_cloud_secret_id: string
    tencent_captcha_cloud_secret_key: string
    aliyun_captcha_access_key_secret: string
    wechat_connect_mp_app_secret: string
    github_oauth_client_secret: string
    google_oauth_client_secret: string
    payment_recharge_bonus_tiers: EditableRechargeBonusTier[]
    // 系统全局限额在加载时补齐 OpenAI 的三个窗口
    default_platform_quotas: DefaultPlatformQuotasMap
  }


  const form = reactive<SettingsForm>({
    registration_enabled: true,
    email_verify_enabled: false,
    registration_email_suffix_whitelist: [],
    registration_email_domain_quota_enabled: false,
    promo_code_enabled: true,
    invitation_code_enabled: false,
    password_reset_enabled: false,
    session_binding_enabled: false,
    step_up_enabled: false,
    audit_log_retention_days: 180,
    default_balance: 0,
    default_platform_quotas: normalizePlatformQuotasMap() as DefaultPlatformQuotasMap,
    default_concurrency: 1,
    default_user_rpm_limit: 0,
    site_name: 'EasySub2api',
    theme_accent: '#0a84ff',
    site_logo: '',
    site_subtitle: 'Pay-as-you-go API Platform',
    api_base_url: '',
    contact_info: '',
    doc_url: '',
    home_content: '',
    compact_home_enabled: false,
    backend_mode_enabled: false,
    hide_ccs_import_button: false,
    payment_min_amount: 1,
    payment_max_amount: 10000,
    payment_daily_limit: 50000,
    payment_max_pending_orders: 3,
    payment_order_timeout_minutes: 30,
    payment_recharge_bonus_tiers: [],
    payment_recharge_fee_rate: 0,
    payment_refund_fee_rate: 3,
    payment_enabled_types: [],
    payment_help_image_url: '',
    payment_help_text: '',
    payment_product_name_prefix: '',
    payment_product_name_suffix: '',
    payment_load_balance_strategy: 'round-robin',
    payment_cancel_rate_limit_enabled: false,
    payment_cancel_rate_limit_max: 10,
    payment_cancel_rate_limit_window: 1,
    payment_cancel_rate_limit_unit: 'day',
    payment_cancel_rate_limit_window_mode: 'rolling',
    payment_alipay_force_qrcode: false,
    payment_alipay_mobile_precreate_deep_link: false,
    table_default_page_size: tablePageSizeDefault,
    table_page_size_options: [10, 20, 50, 100],
    custom_endpoints: [] as Array<{
      name: string
      endpoint: string
      description: string
    }>,
    frontend_url: '',
    smtp_host: '',
    smtp_port: 587,
    smtp_username: '',
    smtp_password: '',
    smtp_password_configured: false,
    smtp_from_email: '',
    smtp_from_name: '',
    smtp_use_tls: true,
    // Cloudflare Turnstile
    turnstile_enabled: false,
    turnstile_site_key: '',
    turnstile_secret_key: '',
    turnstile_secret_key_configured: false,
    tencent_captcha_enabled: false,
    tencent_captcha_app_id: '',
    tencent_captcha_app_secret_key: '',
    tencent_captcha_app_secret_key_configured: false,
    tencent_captcha_cloud_secret_id: '',
    tencent_captcha_cloud_secret_id_configured: false,
    tencent_captcha_cloud_secret_key: '',
    tencent_captcha_cloud_secret_key_configured: false,
    tencent_captcha_region: 'cn',
    aliyun_captcha_enabled: false,
    aliyun_captcha_access_key_id: '',
    aliyun_captcha_access_key_secret: '',
    aliyun_captcha_access_key_secret_configured: false,
    aliyun_captcha_scene_id: '',
    aliyun_captcha_prefix: '',
    aliyun_captcha_region: 'cn',
    api_key_acl_trust_forwarded_ip: true,
    forwarded_client_ip_headers: [],
    wechat_connect_mp_enabled: false,
    wechat_connect_mp_app_id: '',
    wechat_connect_mp_app_secret: '',
    wechat_connect_mp_app_secret_configured: false,
    // GitHub / Google 邮箱快捷登录
    github_oauth_enabled: false,
    github_oauth_client_id: '',
    github_oauth_client_secret: '',
    github_oauth_client_secret_configured: false,
    github_oauth_redirect_url: '',
    github_oauth_frontend_redirect_url: '/auth/oauth/callback',
    google_oauth_enabled: false,
    google_oauth_client_id: '',
    google_oauth_client_secret: '',
    google_oauth_client_secret_configured: false,
    google_oauth_redirect_url: '',
    google_oauth_frontend_redirect_url: '/auth/oauth/callback',
    // Ops monitoring (vNext)
    // 余额与账号限额通知
    balance_low_notify_enabled: false,
    balance_low_notify_threshold: 0,
    balance_low_notify_recharge_url: '',
    account_quota_notify_enabled: false,
    account_quota_notify_emails: [] as NotifyEmailEntry[],
    // Read-only registration prerequisite
    affiliate_enabled: false,
    // Allow user view error requests
  })

  function canonicalDecimalText(value: unknown, maxScale: number): string | null {
    const raw = String(value ?? '').trim()
    const match = /^(\d*)(?:\.(\d*))?$/.exec(raw)
    if (!match || (!match[1] && !match[2]) || (match[2]?.length ?? 0) > maxScale) {
      return null
    }

    const integer = (match[1] || '0').replace(/^0+(?=\d)/, '')
    const fraction = (match[2] || '').replace(/0+$/, '')
    const normalized = fraction ? `${integer}.${fraction}` : integer
    return Number.isFinite(Number(normalized)) ? normalized : null
  }

  function compareCanonicalDecimals(left: string, right: string): number {
    const [leftInteger, leftFraction = ''] = left.split('.')
    const [rightInteger, rightFraction = ''] = right.split('.')
    if (leftInteger.length !== rightInteger.length) {
      return leftInteger.length - rightInteger.length
    }
    const integerComparison = leftInteger.localeCompare(rightInteger)
    if (integerComparison !== 0) return integerComparison

    const scale = Math.max(leftFraction.length, rightFraction.length)
    return leftFraction.padEnd(scale, '0').localeCompare(rightFraction.padEnd(scale, '0'))
  }

  function editableRechargeBonusTiers(value: unknown): EditableRechargeBonusTier[] {
    if (!Array.isArray(value)) return []
    return value
      .map((tier) => {
        const row = tier as Partial<RechargeBonusTier>
        return {
          threshold_cny: canonicalDecimalText(row.threshold_cny, 2) ?? '0',
          bonus_percent: canonicalDecimalText(row.bonus_percent, 2) ?? '0',
        }
      })
      .sort((a, b) => compareCanonicalDecimals(a.threshold_cny, b.threshold_cny))
  }

  function parseRechargeBonusTiers(value: EditableRechargeBonusTier[]): RechargeBonusTier[] | null {
    const normalized = value.map((tier) => ({
      threshold: canonicalDecimalText(tier.threshold_cny, 2),
      bonus: canonicalDecimalText(tier.bonus_percent, 2),
    }))
    if (normalized.some((tier) => tier.threshold == null || tier.bonus == null || Number(tier.bonus) > 100))
      return null

    return normalized
      .sort((a, b) => compareCanonicalDecimals(a.threshold!, b.threshold!))
      .map((tier) => ({
        threshold_cny: Number(tier.threshold),
        bonus_percent: Number(tier.bonus),
      }))
  }

  const invalidRechargeBonusTierRow = computed<number | null>(() => {
    const index = form.payment_recharge_bonus_tiers.findIndex(
      (tier) =>
        canonicalDecimalText(tier.threshold_cny, 2) == null ||
        canonicalDecimalText(tier.bonus_percent, 2) == null ||
        Number(tier.bonus_percent) > 100,
    )
    return index === -1 ? null : index + 1
  })

  const duplicateRechargeBonusTierThreshold = computed<string | null>(() => {
    const seen = new Set<string>()
    for (const tier of form.payment_recharge_bonus_tiers) {
      const threshold = canonicalDecimalText(tier.threshold_cny, 2)
      if (threshold == null) continue
      if (seen.has(threshold)) return threshold
      seen.add(threshold)
    }
    return null
  })

  function addRechargeBonusTier(): void {
    const thresholds = form.payment_recharge_bonus_tiers
      .map((tier) => canonicalDecimalText(tier.threshold_cny, 2))
      .filter((threshold): threshold is string => threshold != null)
      .sort(compareCanonicalDecimals)
    const maximum = thresholds[thresholds.length - 1] ?? '0'
    const [integer] = maximum.split('.')
    const nextThreshold = String(BigInt(integer) + 100n)
    form.payment_recharge_bonus_tiers.push({ threshold_cny: nextThreshold, bonus_percent: '0' })
  }

  function removeRechargeBonusTier(index: number): void {
    form.payment_recharge_bonus_tiers.splice(index, 1)
  }

  // 人机验证 UI 状态：单卡片「总开关 + 服务商单选」，落库仍是三个独立
  // enabled 键（与上游一致），由下面的映射保证同一时间至多一家启用。
  type CaptchaProviderSelection = 'turnstile' | 'tencent' | 'aliyun'

  const captchaProviderSelection = ref<CaptchaProviderSelection>('turnstile')

  function applyCaptchaSelection(provider: CaptchaProviderSelection | null): void {
    form.turnstile_enabled = provider === 'turnstile'
    form.tencent_captcha_enabled = provider === 'tencent'
    form.aliyun_captcha_enabled = provider === 'aliyun'
  }

  const captchaMasterEnabled = computed({
    get: () => form.turnstile_enabled || form.tencent_captcha_enabled || form.aliyun_captcha_enabled,
    set: (enabled: boolean) => applyCaptchaSelection(enabled ? captchaProviderSelection.value : null),
  })

  function selectCaptchaProvider(provider: CaptchaProviderSelection): void {
    captchaProviderSelection.value = provider
    applyCaptchaSelection(provider)
  }

  // 天御中国站与国际站是两套独立账号体系，控制台与文档入口不通用，
  // 按当前选择的站点给出对应链接，避免管理员在错误的控制台里找不到 CaptchaAppId。
  const tencentCaptchaLinks = computed(() =>
    form.tencent_captcha_region === 'intl'
      ? {
          console: 'https://console.tencentcloud.com/captcha/graphical',
          cloudKeys: 'https://console.tencentcloud.com/cam/capi',
          webDocs: 'https://www.tencentcloud.com/document/product/1159/49680',
        }
      : {
          console: 'https://console.cloud.tencent.com/captcha',
          cloudKeys: 'https://console.cloud.tencent.com/cam/capi',
          webDocs: 'https://cloud.tencent.com/document/product/1110/36841',
        },
  )

  function syncCaptchaProviderSelection(): void {
    if (form.tencent_captcha_enabled) {
      captchaProviderSelection.value = 'tencent'
    } else if (form.aliyun_captcha_enabled) {
      captchaProviderSelection.value = 'aliyun'
    } else if (form.turnstile_enabled) {
      captchaProviderSelection.value = 'turnstile'
    }
  }


  const authSourceDefaults = reactive<AuthSourceDefaultsState>(buildAuthSourceDefaultsState({}))

  const authSourceDefaultsMeta = computed(() => [
    {
      source: 'email' as AuthSourceType,
      title: t('admin.settings.authSourceDefaults.sources.email.title'),
      description: t('admin.settings.authSourceDefaults.sources.email.description'),
    },
    {
      source: 'github' as AuthSourceType,
      title: 'GitHub',
      description: localText(
        '通过 GitHub 已验证邮箱首次注册或首次绑定时应用。',
        'Applied on first signup or first bind through a verified GitHub email.',
      ),
    },
    {
      source: 'google' as AuthSourceType,
      title: 'Google',
      description: localText(
        '通过 Google 已验证邮箱首次注册或首次绑定时应用。',
        'Applied on first signup or first bind through a verified Google email.',
      ),
    },
  ])

  const registrationEmailSuffixWhitelistSeparatorKeys = new Set([' ', ',', '，', 'Enter', 'Tab'])

  function removeRegistrationEmailSuffixWhitelistTag(suffix: string) {
    registrationEmailSuffixWhitelistTags.value = registrationEmailSuffixWhitelistTags.value.filter(
      (item) => item !== suffix,
    )
  }

  function addRegistrationEmailSuffixWhitelistTag(raw: string) {
    const suffix = normalizeRegistrationEmailSuffixDomain(raw)
    if (
      !isRegistrationEmailSuffixDomainValid(suffix) ||
      registrationEmailSuffixWhitelistTags.value.includes(suffix)
    ) {
      return
    }
    registrationEmailSuffixWhitelistTags.value = [...registrationEmailSuffixWhitelistTags.value, suffix]
  }

  function commitRegistrationEmailSuffixWhitelistDraft() {
    if (!registrationEmailSuffixWhitelistDraft.value) {
      return
    }
    addRegistrationEmailSuffixWhitelistTag(registrationEmailSuffixWhitelistDraft.value)
    registrationEmailSuffixWhitelistDraft.value = ''
  }

  function handleRegistrationEmailSuffixWhitelistDraftInput() {
    registrationEmailSuffixWhitelistDraft.value = normalizeRegistrationEmailSuffixDomain(
      registrationEmailSuffixWhitelistDraft.value,
    )
  }

  function handleRegistrationEmailSuffixWhitelistDraftKeydown(event: KeyboardEvent) {
    if (event.isComposing) {
      return
    }

    if (registrationEmailSuffixWhitelistSeparatorKeys.has(event.key)) {
      event.preventDefault()
      commitRegistrationEmailSuffixWhitelistDraft()
      return
    }

    if (
      event.key === 'Backspace' &&
      !registrationEmailSuffixWhitelistDraft.value &&
      registrationEmailSuffixWhitelistTags.value.length > 0
    ) {
      registrationEmailSuffixWhitelistTags.value.pop()
    }
  }

  function handleRegistrationEmailSuffixWhitelistPaste(event: ClipboardEvent) {
    const text = event.clipboardData?.getData('text') || ''
    if (!text.trim()) {
      return
    }
    event.preventDefault()
    const tokens = parseRegistrationEmailSuffixWhitelistInput(text)
    for (const token of tokens) {
      addRegistrationEmailSuffixWhitelistTag(token)
    }
  }

  const forwardedClientIpHeaderSeparatorKeys = new Set([' ', ',', '，', 'Enter', 'Tab'])
  const forwardedClientIpHeaderTokenPattern = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/
  const maxForwardedClientIpHeaders = 16

  type ForwardedClientIpHeaderResult = 'added' | 'duplicate' | 'invalid' | 'full'

  function normalizeForwardedClientIpHeader(raw: string): string {
    const header = raw.trim()
    if (!forwardedClientIpHeaderTokenPattern.test(header)) {
      return ''
    }

    return header
      .toLowerCase()
      .split('-')
      .map((part) => `${part.charAt(0).toUpperCase()}${part.slice(1)}`)
      .join('-')
  }

  function normalizeForwardedClientIpHeaders(value: unknown): string[] {
    if (!Array.isArray(value)) {
      return []
    }

    const headers: string[] = []
    const seen = new Set<string>()
    for (const raw of value) {
      if (typeof raw !== 'string') {
        continue
      }
      const header = normalizeForwardedClientIpHeader(raw)
      const key = header.toLowerCase()
      if (!header || seen.has(key) || headers.length >= maxForwardedClientIpHeaders) {
        continue
      }
      seen.add(key)
      headers.push(header)
    }
    return headers
  }

  function removeForwardedClientIpHeader(header: string) {
    form.forwarded_client_ip_headers = form.forwarded_client_ip_headers.filter((item) => item !== header)
  }

  function addForwardedClientIpHeader(raw: string): ForwardedClientIpHeaderResult {
    const header = normalizeForwardedClientIpHeader(raw)
    if (!header) {
      return 'invalid'
    }
    if (form.forwarded_client_ip_headers.some((item) => item.toLowerCase() === header.toLowerCase())) {
      return 'duplicate'
    }
    if (form.forwarded_client_ip_headers.length >= maxForwardedClientIpHeaders) {
      return 'full'
    }
    form.forwarded_client_ip_headers = [...form.forwarded_client_ip_headers, header]
    return 'added'
  }

  function showForwardedClientIpHeaderError(result: ForwardedClientIpHeaderResult) {
    if (result === 'invalid') {
      appStore.showError(t('admin.settings.apiKeyAcl.forwardedClientIpHeaderInvalid'))
    } else if (result === 'full') {
      appStore.showError(
        t('admin.settings.apiKeyAcl.forwardedClientIpHeadersLimit', {
          max: maxForwardedClientIpHeaders,
        }),
      )
    }
  }

  function commitForwardedClientIpHeaderDraft() {
    const draft = forwardedClientIpHeaderDraft.value
    if (!draft) {
      return
    }
    const result = addForwardedClientIpHeader(draft)
    showForwardedClientIpHeaderError(result)
    forwardedClientIpHeaderDraft.value = ''
  }

  function handleForwardedClientIpHeaderKeydown(event: KeyboardEvent) {
    if (event.isComposing) {
      return
    }
    if (forwardedClientIpHeaderSeparatorKeys.has(event.key)) {
      event.preventDefault()
      commitForwardedClientIpHeaderDraft()
      return
    }
    if (
      event.key === 'Backspace' &&
      !forwardedClientIpHeaderDraft.value &&
      form.forwarded_client_ip_headers.length > 0
    ) {
      form.forwarded_client_ip_headers.pop()
    }
  }

  function handleForwardedClientIpHeaderPaste(event: ClipboardEvent) {
    const text = event.clipboardData?.getData('text') || ''
    if (!text.trim()) {
      return
    }
    event.preventDefault()

    let error: ForwardedClientIpHeaderResult | undefined
    for (const token of text.split(/[,，;\r\n]+/)) {
      if (!token.trim()) {
        continue
      }
      const result = addForwardedClientIpHeader(token)
      if (result === 'invalid' || result === 'full') {
        error = result
      }
    }
    if (error) {
      showForwardedClientIpHeaderError(error)
    }
  }

  // Quota notify email helpers
  const addQuotaNotifyEmail = () => {
    if (!form.account_quota_notify_emails) {
      form.account_quota_notify_emails = []
    }
    form.account_quota_notify_emails.push({
      email: '',
      disabled: false,
      verified: true,
    })
  }

  const currentOrigin = typeof window !== 'undefined' ? window.location.origin : ''

  function buildApiCallbackUrl(path: string): string {
    const base = (form.api_base_url || currentOrigin).replace(/\/+$/, '')
    const apiRoot = base.endsWith('/api/v1') ? base : `${base}/api/v1`
    return `${apiRoot}${path.startsWith('/') ? path : `/${path}`}`
  }

  type EmailOAuthProvider = 'github' | 'google'

  const githubOAuthRedirectUrlSuggestion = computed(() => {
    return buildApiCallbackUrl('/auth/oauth/github/callback')
  })

  const googleOAuthRedirectUrlSuggestion = computed(() => {
    return buildApiCallbackUrl('/auth/oauth/google/callback')
  })

  async function setAndCopyEmailOAuthRedirectUrl(provider: EmailOAuthProvider) {
    const url =
      provider === 'github' ? githubOAuthRedirectUrlSuggestion.value : googleOAuthRedirectUrlSuggestion.value
    if (!url) return

    if (provider === 'github') {
      form.github_oauth_redirect_url = url
    } else {
      form.google_oauth_redirect_url = url
    }
    await copyToClipboard(url, localText('回调地址已写入并复制。', 'Callback URL set and copied.'))
  }

  function formatTablePageSizeOptions(options: number[]): string {
    return options.join(', ')
  }

  function parseTablePageSizeOptionsInput(raw: string): number[] | null {
    const tokens = raw
      .split(',')
      .map((token) => token.trim())
      .filter((token) => token.length > 0)

    if (tokens.length === 0) {
      return null
    }

    const parsed = tokens.map((token) => Number(token))
    if (parsed.some((value) => !Number.isInteger(value))) {
      return null
    }

    const deduped = Array.from(new Set(parsed)).sort((a, b) => a - b)
    if (deduped.some((value) => value < tablePageSizeMin || value > tablePageSizeMax)) {
      return null
    }

    return deduped
  }

  function applySettings(settings: SystemSettings, section?: SettingsSection) {
    applySectionResponse(form, settings, section)
    if (!section || section === 'payment') {
      form.payment_load_balance_strategy = settings.payment_load_balance_strategy || 'round-robin'
      form.payment_recharge_bonus_tiers = editableRechargeBonusTiers(settings.payment_recharge_bonus_tiers)
    }
    if (!section || section === 'platform') {
      tablePageSizeOptionsInput.value = formatTablePageSizeOptions(
        Array.isArray(settings.table_page_size_options) ? settings.table_page_size_options : [10, 20, 50, 100],
      )
    }
    if (!section || section === 'operations') {
      form.smtp_password = ''
      smtpPasswordManuallyEdited.value = false
    }
    if (!section || section === 'access') {
      syncCaptchaProviderSelection()
      Object.assign(authSourceDefaults, buildAuthSourceDefaultsState(settings))
      form.default_platform_quotas = normalizePlatformQuotasMap(settings.default_platform_quotas)
      registrationEmailSuffixWhitelistTags.value = normalizeRegistrationEmailSuffixDomains(
        settings.registration_email_suffix_whitelist,
      )
      registrationEmailSuffixWhitelistDraft.value = ''
      form.forwarded_client_ip_headers = normalizeForwardedClientIpHeaders(settings.forwarded_client_ip_headers)
      forwardedClientIpHeaderDraft.value = ''
      form.turnstile_secret_key = ''
      form.tencent_captcha_app_secret_key = ''
      form.tencent_captcha_cloud_secret_id = ''
      form.tencent_captcha_cloud_secret_key = ''
      form.aliyun_captcha_access_key_secret = ''
      form.github_oauth_client_secret = ''
      form.google_oauth_client_secret = ''
    }
    if (!section || section === 'payment') form.wechat_connect_mp_app_secret = ''
  }

  async function loadSettings() {
    loading.value = true
    loadFailed.value = false
    try {
      const settings = await adminSettingsStore.loadSettings()
      applySettings(settings)
    } catch (error: unknown) {
      loadFailed.value = true
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.failedToLoad')))
    } finally {
      loading.value = false
    }
  }

  async function saveSettings(section: SettingsSection) {
    saving.value = true
    try {
      const savePlatform = section === 'platform'
      const saveAccess = section === 'access'
      const savePayment = section === 'payment'
      if (savePayment && invalidRechargeBonusTierRow.value != null) {
        appStore.showError(
          t('admin.settings.payment.invalidBonusTier', {
            row: invalidRechargeBonusTierRow.value,
          }),
        )
        return
      }
      if (savePayment && duplicateRechargeBonusTierThreshold.value != null) {
        appStore.showError(
          t('admin.settings.payment.duplicateBonusThreshold', {
            amount: duplicateRechargeBonusTierThreshold.value,
          }),
        )
        return
      }
      const normalizedRechargeBonusTiers = parseRechargeBonusTiers(form.payment_recharge_bonus_tiers) ?? []
      const normalizedTableDefaultPageSize = Math.floor(Number(form.table_default_page_size))
      if (
        savePlatform &&
        (!Number.isInteger(normalizedTableDefaultPageSize) ||
          normalizedTableDefaultPageSize < tablePageSizeMin ||
          normalizedTableDefaultPageSize > tablePageSizeMax)
      ) {
        appStore.showError(
          t('admin.settings.site.tableDefaultPageSizeRangeError', {
            min: tablePageSizeMin,
            max: tablePageSizeMax,
          }),
        )
        return
      }

      const normalizedTablePageSizeOptions = parseTablePageSizeOptionsInput(tablePageSizeOptionsInput.value)
      if (savePlatform && !normalizedTablePageSizeOptions) {
        appStore.showError(
          t('admin.settings.site.tablePageSizeOptionsFormatError', {
            min: tablePageSizeMin,
            max: tablePageSizeMax,
          }),
        )
        return
      }

      if (savePlatform) {
        form.table_default_page_size = normalizedTableDefaultPageSize
        form.table_page_size_options = normalizedTablePageSizeOptions || []
      }

      form.forwarded_client_ip_headers = normalizeForwardedClientIpHeaders(form.forwarded_client_ip_headers)

      // Validate URL fields — novalidate disables browser-native checks, so we validate here
      const isValidHttpUrl = (url: string): boolean => {
        if (!url) return true
        try {
          const u = new URL(url)
          return u.protocol === 'http:' || u.protocol === 'https:'
        } catch {
          return false
        }
      }
      // Optional URL fields: auto-clear invalid values so they don't cause backend 400 errors
      if (saveAccess && !isValidHttpUrl(form.frontend_url)) form.frontend_url = ''
      if (!isValidHttpUrl(form.doc_url)) form.doc_url = ''
      const payload: UpdateSettingsRequest = {
        registration_enabled: form.registration_enabled,
        email_verify_enabled: form.email_verify_enabled,
        registration_email_suffix_whitelist: registrationEmailSuffixWhitelistTags.value.map((suffix) =>
          suffix.startsWith('*.') ? suffix : `@${suffix}`,
        ),
        registration_email_domain_quota_enabled: form.registration_email_domain_quota_enabled,
        promo_code_enabled: form.promo_code_enabled,
        ...(form.affiliate_enabled ? { invitation_code_enabled: form.invitation_code_enabled } : {}),
        password_reset_enabled: form.password_reset_enabled,
        session_binding_enabled: form.session_binding_enabled,
        step_up_enabled: form.step_up_enabled,
        // 清空数字框时 v-model.number 会得到空串，后端 int 字段解析空串会 400 拒绝整次保存；
        // 空/非法值回退默认 180（与后端 parseAuditLogRetentionDays("") 语义一致，0 仍表示永久保留）。
        audit_log_retention_days: Number.isFinite(form.audit_log_retention_days)
          ? form.audit_log_retention_days
          : 180,
        default_balance: form.default_balance,
        default_concurrency: form.default_concurrency,
        default_user_rpm_limit: form.default_user_rpm_limit,
        site_name: form.site_name,
        theme_accent: form.theme_accent,
        site_logo: form.site_logo,
        site_subtitle: form.site_subtitle,
        api_base_url: form.api_base_url,
        contact_info: form.contact_info,
        doc_url: form.doc_url,
        home_content: form.home_content,
        compact_home_enabled: form.compact_home_enabled,
        backend_mode_enabled: form.backend_mode_enabled,
        hide_ccs_import_button: form.hide_ccs_import_button,
        table_default_page_size: form.table_default_page_size,
        table_page_size_options: form.table_page_size_options,
        custom_endpoints: form.custom_endpoints,
        frontend_url: form.frontend_url,
        smtp_host: form.smtp_host,
        smtp_port: form.smtp_port,
        smtp_username: form.smtp_username,
        smtp_password: form.smtp_password || undefined,
        smtp_from_email: form.smtp_from_email,
        smtp_from_name: form.smtp_from_name,
        smtp_use_tls: form.smtp_use_tls,
        turnstile_enabled: form.turnstile_enabled,
        turnstile_site_key: form.turnstile_site_key,
        turnstile_secret_key: form.turnstile_secret_key || undefined,
        tencent_captcha_enabled: form.tencent_captcha_enabled,
        tencent_captcha_app_id: form.tencent_captcha_app_id,
        tencent_captcha_app_secret_key: form.tencent_captcha_app_secret_key || undefined,
        tencent_captcha_cloud_secret_id: form.tencent_captcha_cloud_secret_id || undefined,
        tencent_captcha_cloud_secret_key: form.tencent_captcha_cloud_secret_key || undefined,
        tencent_captcha_region: form.tencent_captcha_region,
        aliyun_captcha_enabled: form.aliyun_captcha_enabled,
        aliyun_captcha_access_key_id: form.aliyun_captcha_access_key_id,
        aliyun_captcha_access_key_secret: form.aliyun_captcha_access_key_secret || undefined,
        aliyun_captcha_scene_id: form.aliyun_captcha_scene_id,
        aliyun_captcha_prefix: form.aliyun_captcha_prefix,
        aliyun_captcha_region: form.aliyun_captcha_region,
        api_key_acl_trust_forwarded_ip: form.api_key_acl_trust_forwarded_ip,
        forwarded_client_ip_headers: form.forwarded_client_ip_headers,
        wechat_connect_mp_enabled: form.wechat_connect_mp_enabled,
        wechat_connect_mp_app_id: form.wechat_connect_mp_app_id.trim(),
        wechat_connect_mp_app_secret: form.wechat_connect_mp_app_secret || undefined,
        github_oauth_enabled: form.github_oauth_enabled,
        github_oauth_client_id: form.github_oauth_client_id,
        github_oauth_client_secret: form.github_oauth_client_secret || undefined,
        github_oauth_redirect_url: form.github_oauth_redirect_url,
        github_oauth_frontend_redirect_url: form.github_oauth_frontend_redirect_url,
        google_oauth_enabled: form.google_oauth_enabled,
        google_oauth_client_id: form.google_oauth_client_id,
        google_oauth_client_secret: form.google_oauth_client_secret || undefined,
        google_oauth_redirect_url: form.google_oauth_redirect_url,
        google_oauth_frontend_redirect_url: form.google_oauth_frontend_redirect_url,
        // Payment configuration
        payment_min_amount: Number(form.payment_min_amount) || 0,
        payment_max_amount: Number(form.payment_max_amount) || 0,
        payment_daily_limit: Number(form.payment_daily_limit) || 0,
        payment_max_pending_orders: Number(form.payment_max_pending_orders) || 0,
        payment_order_timeout_minutes: Number(form.payment_order_timeout_minutes) || 0,
        payment_recharge_bonus_tiers: normalizedRechargeBonusTiers,
        payment_recharge_fee_rate: Number(form.payment_recharge_fee_rate) || 0,
        payment_refund_fee_rate: Number(form.payment_refund_fee_rate) || 0,
        payment_enabled_types: form.payment_enabled_types,
        payment_load_balance_strategy: form.payment_load_balance_strategy,
        payment_product_name_prefix: form.payment_product_name_prefix,
        payment_product_name_suffix: form.payment_product_name_suffix,
        payment_help_image_url: form.payment_help_image_url,
        payment_help_text: form.payment_help_text,
        payment_cancel_rate_limit_enabled: form.payment_cancel_rate_limit_enabled,
        payment_cancel_rate_limit_max: Number(form.payment_cancel_rate_limit_max) || 10,
        payment_cancel_rate_limit_window: Number(form.payment_cancel_rate_limit_window) || 1,
        payment_cancel_rate_limit_unit: form.payment_cancel_rate_limit_unit,
        payment_cancel_rate_limit_window_mode: form.payment_cancel_rate_limit_window_mode,
        payment_alipay_force_qrcode: form.payment_alipay_force_qrcode,
        payment_alipay_mobile_precreate_deep_link: form.payment_alipay_mobile_precreate_deep_link,
        // 余额与账号限额通知
        balance_low_notify_enabled: form.balance_low_notify_enabled,
        balance_low_notify_threshold: Number(form.balance_low_notify_threshold) || 0,
        balance_low_notify_recharge_url: form.balance_low_notify_recharge_url || currentOrigin,
        account_quota_notify_enabled: form.account_quota_notify_enabled,
        account_quota_notify_emails: (form.account_quota_notify_emails || []).filter(
          (e) => e.email.trim() !== '',
        ),
      }

      payload.default_platform_quotas = sanitizePlatformQuotasMap(form.default_platform_quotas)
      appendAuthSourceDefaultsToUpdateRequest(payload, authSourceDefaults)

      const requestPayload = pickSectionPayload(payload, section)
      const updated = await settingsStepUp.run(() => adminAPI.settings.updateSettings(requestPayload))
      applySettings(updated, section)
      await refreshAvailability()
      lastSavedSection.value = section
      appStore.showSuccess(t('admin.settings.settingsSaved'))
    } catch (error: unknown) {
      // 用户取消 step-up 验证：静默返回，不弹错误
      if (isStepUpCancelled(error)) {
        return
      }
      if (isStepUpBlocked(error)) {
        appStore.showError(
          stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
            ? t('stepUp.adminApiKeyForbidden')
            : t('stepUp.notEnabled'),
        )
        return
      }
      // 开启 step-up 开关但本人未启用 2FA：给出可操作的专用提示
      if ((error as { reason?: string })?.reason === 'STEP_UP_ENABLE_REQUIRES_TOTP') {
        appStore.showError(t('admin.settings.security.stepUpEnableRequiresTotp'))
        return
      }
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.failedToSave')))
    } finally {
      saving.value = false
    }
  }

  async function testSmtpConnection() {
    testingSmtp.value = true
    try {
      const smtpPasswordForTest = smtpPasswordManuallyEdited.value ? form.smtp_password : ''
      const result = await adminAPI.settings.testSmtpConnection({
        smtp_host: form.smtp_host,
        smtp_port: form.smtp_port,
        smtp_username: form.smtp_username,
        smtp_password: smtpPasswordForTest,
        smtp_use_tls: form.smtp_use_tls,
      })
      // API returns { message: "..." } on success, errors are thrown as exceptions
      appStore.showSuccess(result.message || t('admin.settings.smtpConnectionSuccess'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.failedToTestSmtp')))
    } finally {
      testingSmtp.value = false
    }
  }

  async function sendTestEmail() {
    if (!testEmailAddress.value) {
      appStore.showError(t('admin.settings.testEmail.enterRecipientHint'))
      return
    }

    sendingTestEmail.value = true
    try {
      const smtpPasswordForSend = smtpPasswordManuallyEdited.value ? form.smtp_password : ''
      const result = await adminAPI.settings.sendTestEmail({
        email: testEmailAddress.value,
        smtp_host: form.smtp_host,
        smtp_port: form.smtp_port,
        smtp_username: form.smtp_username,
        smtp_password: smtpPasswordForSend,
        smtp_from_email: form.smtp_from_email,
        smtp_from_name: form.smtp_from_name,
        smtp_use_tls: form.smtp_use_tls,
      })
      // API returns { message: "..." } on success, errors are thrown as exceptions
      appStore.showSuccess(result.message || t('admin.settings.testEmailSent'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.failedToSendTestEmail')))
    } finally {
      sendingTestEmail.value = false
    }
  }

  // Admin API Key 方法
  async function loadAdminApiKey() {
    adminApiKeyLoading.value = true
    try {
      const status = await adminAPI.settings.getAdminApiKey()
      adminApiKeyExists.value = status.exists
      adminApiKeyMasked.value = status.masked_key
    } catch (_error: unknown) {
      // Silent fail - admin API key status is non-critical
    } finally {
      adminApiKeyLoading.value = false
    }
  }

  async function createAdminApiKey() {
    if (!adminApiKeyExists.value) return
    adminApiKeyOperating.value = true
    try {
      const result = await settingsStepUp.run(() => adminAPI.settings.regenerateAdminApiKey())
      newAdminApiKey.value = result.key
      adminApiKeyExists.value = true
      adminApiKeyMasked.value = result.key.substring(0, 10) + '...' + result.key.slice(-4)
      appStore.showSuccess(t('admin.settings.adminApiKey.keyGenerated'))
    } catch (error: unknown) {
      if (isStepUpCancelled(error)) return
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      adminApiKeyOperating.value = false
    }
  }

  async function regenerateAdminApiKey() {
    if (!confirm(t('admin.settings.adminApiKey.regenerateConfirm'))) return
    await createAdminApiKey()
  }

  async function deleteAdminApiKey() {
    if (!confirm(t('admin.settings.adminApiKey.deleteConfirm'))) return
    adminApiKeyOperating.value = true
    try {
      await settingsStepUp.run(() => adminAPI.settings.deleteAdminApiKey())
      adminApiKeyExists.value = false
      adminApiKeyMasked.value = ''
      newAdminApiKey.value = ''
      appStore.showSuccess(t('admin.settings.adminApiKey.keyDeleted'))
    } catch (error: unknown) {
      if (isStepUpCancelled(error)) return
      appStore.showError(extractApiErrorMessage(error, t('common.error')))
    } finally {
      adminApiKeyOperating.value = false
    }
  }

  function copyNewKey() {
    navigator.clipboard
      .writeText(newAdminApiKey.value)
      .then(() => {
        appStore.showSuccess(t('admin.settings.adminApiKey.keyCopied'))
      })
      .catch(() => {
        appStore.showError(t('common.copyFailed'))
      })
  }

  // Panel API Rate Limit 方法
  async function loadPanelRateLimitSettings() {
    panelRateLimitLoading.value = true
    try {
      const settings = await adminAPI.settings.getPanelRateLimitSettings()
      Object.assign(panelRateLimitForm, settings)
    } catch (_error: unknown) {
      // Silent fail - settings will use defaults
    } finally {
      panelRateLimitLoading.value = false
    }
  }

  async function savePanelRateLimitSettings() {
    panelRateLimitSaving.value = true
    try {
      const updated = await adminAPI.settings.updatePanelRateLimitSettings({
        enabled: panelRateLimitForm.enabled,
        user_rpm: panelRateLimitForm.user_rpm,
        heavy_rpm: panelRateLimitForm.heavy_rpm,
        exempt_admin: panelRateLimitForm.exempt_admin,
        public_ip_rpm: panelRateLimitForm.public_ip_rpm,
      })
      Object.assign(panelRateLimitForm, updated)
      appStore.showSuccess(t('admin.settings.panelRateLimit.saved'))
    } catch (error: unknown) {
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.panelRateLimit.saveFailed')))
    } finally {
      panelRateLimitSaving.value = false
    }
  }

  // ==================== Provider Management ====================

  const allPaymentTypes = computed(() => [
    { value: 'easypay', label: t('payment.methods.easypay') },
    { value: 'alipay', label: t('payment.methods.alipay') },
    { value: 'wxpay', label: t('payment.methods.wxpay') },
    { value: 'stripe', label: t('payment.methods.stripe') },
    { value: 'airwallex', label: t('payment.methods.airwallex') },
  ])

  function isPaymentTypeEnabled(type: string): boolean {
    return form.payment_enabled_types.includes(type)
  }

  const hasAnyPaymentTypeEnabled = computed(() => form.payment_enabled_types.length > 0)

  function togglePaymentType(type: string) {
    if (form.payment_enabled_types.includes(type)) {
      form.payment_enabled_types = form.payment_enabled_types.filter((t) => t !== type)
      // Disable all provider instances matching this type
      disableProvidersByType(type)
    } else {
      form.payment_enabled_types = [...form.payment_enabled_types, type]
    }
  }

  async function disableProvidersByType(type: string) {
    const matching = providers.value.filter((p) => p.provider_key === type && p.enabled)
    for (const p of matching) {
      try {
        await adminAPI.payment.updateProvider(p.id, { enabled: false })
        p.enabled = false
      } catch (err: unknown) {
        slog('disable provider failed', p.id, err)
      }
    }
    if (matching.length) await refreshAvailability()
  }

  function slog(...args: unknown[]) {
    console.warn('[payment]', ...args)
  }

  const providersLoading = ref(false)
  const providerSaving = ref(false)
  const providers = ref<ProviderInstance[]>([])
  const showProviderDialog = ref(false)
  const showDeleteProviderDialog = ref(false)
  const editingProvider = ref<ProviderInstance | null>(null)
  const deletingProviderId = ref<string | null>(null)
  const providerDialogRef = handleRef<React.ComponentRef<typeof PaymentProviderDialog> | null>(null)

  const providerKeyOptions = computed(() => [
    { value: 'easypay', label: t('admin.settings.payment.providerEasypay') },
    { value: 'alipay', label: t('admin.settings.payment.providerAlipay') },
    { value: 'wxpay', label: t('admin.settings.payment.providerWxpay') },
    { value: 'stripe', label: t('admin.settings.payment.providerStripe') },
    { value: 'airwallex', label: t('admin.settings.payment.providerAirwallex') },
  ])

  const enabledProviderKeyOptions = computed(() => {
    const enabled = form.payment_enabled_types
    return providerKeyOptions.value.filter((opt) => enabled.includes(opt.value))
  })

  const loadBalanceOptions = computed(() => [
    {
      value: 'round-robin',
      label: t('admin.settings.payment.strategyRoundRobin'),
    },
    {
      value: 'least-amount',
      label: t('admin.settings.payment.strategyLeastAmount'),
    },
  ])

  const cancelRateLimitUnitOptions = computed(() => [
    {
      value: 'minute',
      label: t('admin.settings.payment.cancelRateLimitUnitMinute'),
    },
    { value: 'hour', label: t('admin.settings.payment.cancelRateLimitUnitHour') },
    { value: 'day', label: t('admin.settings.payment.cancelRateLimitUnitDay') },
  ])

  const cancelRateLimitModeOptions = computed(() => [
    {
      value: 'rolling',
      label: t('admin.settings.payment.cancelRateLimitWindowModeRolling'),
    },
    {
      value: 'fixed',
      label: t('admin.settings.payment.cancelRateLimitWindowModeFixed'),
    },
  ])

  type ProviderEnablementCandidate = Pick<
    ProviderInstance,
    'id' | 'provider_key' | 'supported_types' | 'enabled' | 'name'
  >

  function getProviderVisibleMethods(provider: ProviderEnablementCandidate): Array<'alipay' | 'wxpay'> {
    if (!provider.enabled) {
      return []
    }

    const supportedTypes = Array.isArray(provider.supported_types) ? provider.supported_types : []
    const methods = new Set<'alipay' | 'wxpay'>()
    const addMethod = (type: string) => {
      const method = normalizeVisibleMethod(type)
      if (method === 'alipay' || method === 'wxpay') {
        methods.add(method)
      }
    }

    if (provider.provider_key === 'alipay') {
      if (supportedTypes.length === 0) {
        methods.add('alipay')
      } else {
        supportedTypes.forEach((type) => {
          if (normalizeVisibleMethod(type) === 'alipay') {
            methods.add('alipay')
          }
        })
      }
    } else if (provider.provider_key === 'wxpay') {
      if (supportedTypes.length === 0) {
        methods.add('wxpay')
      } else {
        supportedTypes.forEach((type) => {
          if (normalizeVisibleMethod(type) === 'wxpay') {
            methods.add('wxpay')
          }
        })
      }
    } else if (provider.provider_key === 'easypay') {
      supportedTypes.forEach(addMethod)
    }

    return Array.from(methods)
  }

  function findProviderEnablementConflict(
    candidate: ProviderEnablementCandidate,
  ): { method: 'alipay' | 'wxpay'; conflicting: ProviderInstance } | null {
    const claimedMethods = getProviderVisibleMethods(candidate)
    if (claimedMethods.length === 0) {
      return null
    }

    for (const other of providers.value) {
      if (other.id === candidate.id || !other.enabled) {
        continue
      }

      const otherMethods = getProviderVisibleMethods(other)
      const matchedMethod = claimedMethods.find((method) => otherMethods.includes(method))
      if (matchedMethod) {
        return {
          method: matchedMethod,
          conflicting: other,
        }
      }
    }

    return null
  }

  function showProviderEnablementConflict(conflict: {
    method: 'alipay' | 'wxpay'
    conflicting: ProviderInstance
  }) {
    appStore.showError(
      t('admin.settings.payment.enableConflict', {
        method: t(`payment.methods.${conflict.method}`),
        provider: conflict.conflicting.name,
      }),
    )
  }

  async function refreshAvailability() {
    await Promise.all([appStore.fetchPublicSettings(true), adminSettingsStore.fetch(true)])
  }

  async function loadProviders() {
    providersLoading.value = true
    try {
      const res = await adminAPI.payment.getProviders()
      // Normalize supported_types: backend returns null when the list is empty
      // (Go nil slice → JSON null). Without this, ProviderCard's isSelected()
      // throws TypeError on null.includes(), causing the card to vanish.
      providers.value = (res.data || []).map((p) => ({
        ...p,
        supported_types: Array.isArray(p.supported_types) ? p.supported_types : [],
      }))
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      providersLoading.value = false
    }
  }

  function openCreateProvider() {
    editingProvider.value = null
    providerDialogRef.value?.reset(enabledProviderKeyOptions.value[0]?.value || 'easypay')
    showProviderDialog.value = true
  }

  function openEditProvider(provider: ProviderInstance) {
    editingProvider.value = provider
    providerDialogRef.value?.loadProvider(provider)
    showProviderDialog.value = true
  }

  async function handleSaveProvider(payload: Partial<ProviderInstance>) {
    providerSaving.value = true
    try {
      const candidate: ProviderEnablementCandidate = {
        id: editingProvider.value?.id ?? '',
        provider_key: payload.provider_key ?? editingProvider.value?.provider_key ?? '',
        supported_types: payload.supported_types ?? editingProvider.value?.supported_types ?? [],
        enabled: payload.enabled ?? editingProvider.value?.enabled ?? false,
        name: payload.name ?? editingProvider.value?.name ?? '',
      }
      const conflict = findProviderEnablementConflict(candidate)
      if (conflict) {
        showProviderEnablementConflict(conflict)
        return
      }

      if (editingProvider.value) {
        await adminAPI.payment.updateProvider(editingProvider.value.id, payload)
      } else {
        await adminAPI.payment.createProvider(payload)
      }
      showProviderDialog.value = false
      // Reload full list (API returns decrypted/formatted data with correct sort order)
      await Promise.all([loadProviders(), refreshAvailability()])
      // Auto-save settings so provider changes take effect immediately
      await saveSettings('payment')
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      providerSaving.value = false
    }
  }

  async function handleToggleField(
    provider: ProviderInstance,
    field: 'enabled' | 'refund_enabled' | 'allow_user_refund',
  ) {
    let newValue: boolean
    if (field === 'enabled') newValue = !provider.enabled
    else if (field === 'refund_enabled') newValue = !provider.refund_enabled
    else newValue = !provider.allow_user_refund

    if (field === 'enabled' && newValue) {
      const conflict = findProviderEnablementConflict({
        id: provider.id,
        provider_key: provider.provider_key,
        supported_types: provider.supported_types,
        enabled: true,
        name: provider.name,
      })
      if (conflict) {
        showProviderEnablementConflict(conflict)
        return
      }
    }

    const payload: Record<string, boolean> = { [field]: newValue }
    // Cascade: turning off refund_enabled also turns off allow_user_refund
    if (field === 'refund_enabled' && !newValue) {
      payload.allow_user_refund = false
    }
    try {
      await adminAPI.payment.updateProvider(provider.id, payload)
      await Promise.all([loadProviders(), refreshAvailability()])
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  async function handleToggleType(provider: ProviderInstance, type: string) {
    const currentTypes = Array.isArray(provider.supported_types) ? provider.supported_types : []
    const updated = currentTypes.includes(type)
      ? currentTypes.filter((t) => t !== type)
      : [...currentTypes, type]
    const conflict = findProviderEnablementConflict({
      id: provider.id,
      provider_key: provider.provider_key,
      supported_types: updated,
      enabled: provider.enabled,
      name: provider.name,
    })
    if (conflict) {
      showProviderEnablementConflict(conflict)
      return
    }
    try {
      await adminAPI.payment.updateProvider(provider.id, {
        supported_types: updated,
      } as any)
      await Promise.all([loadProviders(), refreshAvailability()])
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  function confirmDeleteProvider(provider: ProviderInstance) {
    deletingProviderId.value = provider.id
    showDeleteProviderDialog.value = true
  }

  async function handleReorderProviders(updates: { id: string; sort_order: number }[]) {
    try {
      await Promise.all(
        updates.map((u) =>
          adminAPI.payment.updateProvider(u.id, {
            sort_order: u.sort_order,
          } as Partial<ProviderInstance>),
        ),
      )
      await Promise.all([loadProviders(), refreshAvailability()])
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
      loadProviders()
    }
  }

  async function handleDeleteProvider() {
    if (!deletingProviderId.value) return
    try {
      await adminAPI.payment.deleteProvider(deletingProviderId.value)
      appStore.showSuccess(t('common.deleted'))
      showDeleteProviderDialog.value = false
      await Promise.all([loadProviders(), refreshAvailability()])
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    }
  }

  function loadSectionData(section: SettingsSection) {
    if (section === 'access') {
      void loadAdminApiKey()
      void loadPanelRateLimitSettings()
    }
    if (section === 'payment') void loadProviders()
  }

  watch(settingsSection, loadSectionData)

  onMounted(() => {
    void loadSettings()
    loadSectionData(settingsSection.value)
  })

  const $ = ui.bindings({
    loading,
    t,
    settingsSection,
    topics,
    activeTopic,
    saving,
    lastSavedSection,
    adminApiKeyLoading,
    adminApiKeyOperating,
    createAdminApiKey,
    adminApiKeyExists,
    adminApiKeyMasked,
    regenerateAdminApiKey,
    deleteAdminApiKey,
    newAdminApiKey,
    copyNewKey,
    isTabVisible,
    form,
    registrationEmailSuffixWhitelistTags,
    removeRegistrationEmailSuffixWhitelistTag,
    handleRegistrationEmailSuffixWhitelistDraftInput,
    handleRegistrationEmailSuffixWhitelistDraftKeydown,
    commitRegistrationEmailSuffixWhitelistDraft,
    handleRegistrationEmailSuffixWhitelistPaste,
    registrationEmailSuffixWhitelistDraft,
    removeForwardedClientIpHeader,
    handleForwardedClientIpHeaderKeydown,
    commitForwardedClientIpHeaderDraft,
    handleForwardedClientIpHeaderPaste,
    forwardedClientIpHeaderDraft,
    panelRateLimitLoading,
    panelRateLimitForm,
    panelRateLimitSaving,
    savePanelRateLimitSettings,
    captchaMasterEnabled,
    captchaProviderSelection,
    selectCaptchaProvider,
    tencentCaptchaLinks,
    localText,
    setAndCopyEmailOAuthRedirectUrl,
    githubOAuthRedirectUrlSuggestion,
    googleOAuthRedirectUrlSuggestion,
    authSourceDefaultsMeta,
    authSourceDefaults,
    tablePageSizeOptionsInput,
    paymentGuideHref,
    addRechargeBonusTier,
    removeRechargeBonusTier,
    invalidRechargeBonusTierRow,
    duplicateRechargeBonusTierThreshold,
    loadBalanceOptions,
    cancelRateLimitModeOptions,
    cancelRateLimitUnitOptions,
    allPaymentTypes,
    togglePaymentType,
    isPaymentTypeEnabled,
    paymentMethodsHref,
    providers,
    providersLoading,
    hasAnyPaymentTypeEnabled,
    loadProviders,
    openCreateProvider,
    openEditProvider,
    confirmDeleteProvider,
    handleToggleField,
    handleToggleType,
    handleReorderProviders,
    testingSmtp,
    testSmtpConnection,
    loadFailed,
    smtpPasswordManuallyEdited,
    testEmailAddress,
    sendingTestEmail,
    sendTestEmail,
    currentOrigin,
    addQuotaNotifyEmail,
    hasSectionSave,
    showProviderDialog,
    providerSaving,
    editingProvider,
    providerKeyOptions,
    enabledProviderKeyOptions,
    handleSaveProvider,
    showDeleteProviderDialog,
    handleDeleteProvider,
    settingsStepUp,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-69ebd0059': '' })}>
      {
        <div className="min-w-0 w-full">
          {$.loading ? (
            <LoadingState {...ui.props({ 'data-s-69ebd0059': '', variant: 'page' })} />
          ) : (
            <form
              onSubmit={event => {
                event.preventDefault()
                if (!saving.value && !loadFailed.value) void saveSettings(settingsSection.value)
              }}
              className="settings-page-form pb-6"
              noValidate
            >
              <AdminPageLayout table={false} slots={{
                filters: () => $.topics.length > 0 && (
                  <nav
                    className={$.settingsSection === 'platform' ? 'platform-topics' : 'settings-directory__topics admin-row'}
                    aria-label={$.t('admin.settings.sections.' + $.settingsSection)}
                  >
                    {ui.list($.topics, (topic) => (
                      <LiquidButton
                        key={topic}
                        variant="ghost"
                        type="button"
                        aria-pressed={$.activeTopic === topic}
                        className={$.settingsSection === 'platform' ? 'h-8 px-2 sm:px-3 aria-pressed:bg-card aria-pressed:text-primary aria-pressed:shadow-xs' : undefined}
                        onClick={() => { $.activeTopic = topic }}
                      >
                        {$.t('admin.settings.topics.' + topic)}
                      </LiquidButton>
                    ))}
                  </nav>
                ),
                actions: () => $.hasSectionSave && $.activeTopic !== 'backup' && (
                  <>
                    {!$.saving && $.lastSavedSection === $.settingsSection ? (
                      <p className="settings-save-status hidden sm:block" role="status">
                        {$.t('common.saved')}
                      </p>
                    ) : null}
                    <LiquidButton type="submit" disabled={$.saving || $.loadFailed} aria-busy={$.saving}>
                      <LoadingButtonContent loading={$.saving} loadingText={$.t('admin.settings.saving')}>
                        {$.settingsSection === 'platform' ? $.t('common.save') : $.t('admin.settings.saveSettings')}
                      </LoadingButtonContent>
                    </LiquidButton>
                  </>
                ),
              }}>
              {$.isTabVisible('security') ? (
                <div
                  {...ui.dom({
                    'data-s-69ebd0059': '',
                    hidden: !($.activeTopic === 'keys'),
                    className: 'views-admin-settings-view__form',
                  })}
                >
                  {<AdminAccessKeysSettings {...ui.props({ 'data-s-69ebd0059': '' })} />}
                  {$.adminApiKeyExists ? (
                    <details data-s-69ebd0059="" className="card">
                      {
                        <summary data-s-69ebd0059="" className="cursor-pointer px-6 py-4 font-medium">
                          {ui.text($.t('adminAccessKeys.legacy'))}
                        </summary>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.adminApiKey.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.adminApiKey.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-5 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-6">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-7">
                                  {
                                    <Icon
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        name: 'exclamationTriangle',
                                        size: 'md',
                                        className: 'views-admin-settings-view__icon',
                                      })}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-2"
                                    >
                                      {ui.text($.t('admin.settings.adminApiKey.securityWarning'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {$.adminApiKeyLoading ? (
                            <LoadingState
                              {...ui.props({
                                'data-s-69ebd0059': '',
                                variant: 'inline',
                                className: 'views-admin-settings-view__panel-8',
                              })}
                            />
                          ) : !$.adminApiKeyExists ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                              {
                                <span data-s-69ebd0059="" className="views-admin-settings-view__text">
                                  {ui.text($.t('admin.settings.adminApiKey.notConfigured'))}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    size: 'sm',
                                    'aria-busy': $.adminApiKeyOperating,
                                    type: 'button',
                                    onClick: $.createAdminApiKey,
                                    disabled: $.adminApiKeyOperating,
                                    className: '',
                                  })}
                                >
                                  {
                                    <LoadingButtonContent
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        loading: $.adminApiKeyOperating,
                                        loadingText: $.t('admin.settings.adminApiKey.creating'),
                                      })}
                                    >
                                      {ui.text($.t('admin.settings.adminApiKey.create'))}
                                    </LoadingButtonContent>
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ) : (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-11">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label"
                                        >
                                          {ui.text($.t('admin.settings.adminApiKey.currentKey'))}
                                        </label>
                                      }
                                      {
                                        <code data-s-69ebd0059="" className="views-admin-settings-view__code">
                                          {ui.text($.adminApiKeyMasked)}
                                        </code>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-12">
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'outline',
                                            size: 'sm',
                                            type: 'button',
                                            onClick: $.regenerateAdminApiKey,
                                            disabled: $.adminApiKeyOperating,
                                            className: '',
                                          })}
                                        >
                                          {ui.text(
                                            $.adminApiKeyOperating
                                              ? $.t('admin.settings.adminApiKey.regenerating')
                                              : $.t('admin.settings.adminApiKey.regenerate'),
                                          )}
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'outline',
                                            size: 'sm',
                                            type: 'button',
                                            onClick: $.deleteAdminApiKey,
                                            disabled: $.adminApiKeyOperating,
                                            className:
                                              'views-admin-settings-view__action',
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.adminApiKey.delete'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {$.newAdminApiKey ? (
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-13">
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-3"
                                    >
                                      {ui.text($.t('admin.settings.adminApiKey.keyWarning'))}
                                    </p>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-14">
                                      {
                                        <code
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__code-2"
                                        >
                                          {ui.text($.newAdminApiKey)}
                                        </code>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            size: 'sm',
                                            type: 'button',
                                            onClick: $.copyNewKey,
                                            className:
                                              'views-admin-settings-view__action-2',
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.adminApiKey.copyKey'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-4"
                                    >
                                      {ui.text($.t('admin.settings.adminApiKey.usage'))}
                                    </p>
                                  }
                                </div>
                              ) : null}
                            </div>
                          )}
                        </div>
                      }
                    </details>
                  ) : null}
                </div>
              ) : null}
              {$.isTabVisible('security') ? (
                <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'registration'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.registration.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.registration.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-15 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.enableRegistration'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.enableRegistrationHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.registration_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.registration_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.emailVerification'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.emailVerificationHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.email_verify_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.email_verify_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                  {ui.text($.t('admin.settings.registration.emailSuffixWhitelist'))}
                                </label>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                  {ui.text($.t('admin.settings.registration.emailSuffixWhitelistHint'))}
                                </p>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-33">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-34">
                                      {ui.list($.registrationEmailSuffixWhitelistTags, (suffix) => (
                                        <span
                                          key={suffix}
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-8"
                                        >
                                          {<span data-s-69ebd0059="">{ui.text(suffix)}</span>}
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                className: 'views-admin-settings-view__action-11',
                                                onClick: () => {
                                                  $.removeRegistrationEmailSuffixWhitelistTag(suffix)
                                                },
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    name: 'x',
                                                    size: 'xs',
                                                    className: 'views-admin-settings-view__icon-4',
                                                    strokeWidth: 2,
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </span>
                                      ))}
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-35"
                                        >
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-4',
                                                  placeholder: $.t(
                                                    'admin.settings.registration.emailSuffixWhitelistPlaceholder',
                                                  ),
                                                  onInput: () => {
                                                    $.handleRegistrationEmailSuffixWhitelistDraftInput
                                                  },
                                                  onKeyDown: () => {
                                                    $.handleRegistrationEmailSuffixWhitelistDraftKeydown
                                                  },
                                                  onBlur: $.commitRegistrationEmailSuffixWhitelistDraft,
                                                  onPaste: $.handleRegistrationEmailSuffixWhitelistPaste,
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.registrationEmailSuffixWhitelistDraft,
                                                  ($next: any) => {
                                                    $.registrationEmailSuffixWhitelistDraft = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-11">
                                  {ui.text($.t('admin.settings.registration.emailSuffixWhitelistInputHint'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.emailDomainQuota'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.emailDomainQuotaHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.registration_email_domain_quota_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.registration_email_domain_quota_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {<RegistrationEmailBlacklistEditor {...ui.props({ 'data-s-69ebd0059': '' })} />}
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.promoCode'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.promoCodeHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.promo_code_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.promo_code_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.invitationCode'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.invitationCodeHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    disabled: !$.form.affiliate_enabled,
                                    modelValue: $.form.invitation_code_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.invitation_code_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.email_verify_enabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.registration.passwordReset'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.passwordResetHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.password_reset_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.password_reset_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          ) : null}
                          {$.form.email_verify_enabled && $.form.password_reset_enabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                  {ui.text($.t('admin.settings.registration.frontendUrl'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-69ebd0059': '',
                                      type: 'url',
                                      className: 'input',
                                      placeholder: $.t('admin.settings.registration.frontendUrlPlaceholder'),
                                    },
                                    ui.control(
                                      'input',
                                      'url',
                                      $.form.frontend_url,
                                      ($next: any) => {
                                        $.form.frontend_url = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-6">
                                  {ui.text($.t('admin.settings.registration.frontendUrlHint'))}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.security.stepUp'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.security.stepUpHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.step_up_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.step_up_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.security.sessionBinding'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.security.sessionBindingHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.session_binding_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.session_binding_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.security.auditRetention'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.security.auditRetentionHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-69ebd0059': '',
                                      type: 'number',
                                      min: '0',
                                      className: 'views-admin-settings-view__field-5 input',
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.form.audit_log_retention_days,
                                      ($next: any) => {
                                        $.form.audit_log_retention_days = $next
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
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'registration'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.apiKeyAcl.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.apiKeyAcl.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-15 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-38">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.apiKeyAcl.trustForwardedIp'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.apiKeyAcl.trustForwardedIpHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.api_key_acl_trust_forwarded_ip,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.api_key_acl_trust_forwarded_ip = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.api_key_acl_trust_forwarded_ip ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <label
                                  data-s-69ebd0059=""
                                  htmlFor="forwarded-client-ip-headers"
                                  className="views-admin-settings-view__label-2"
                                >
                                  {ui.text($.t('admin.settings.apiKeyAcl.forwardedClientIpHeaders'))}
                                </label>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                  {ui.text($.t('admin.settings.apiKeyAcl.forwardedClientIpHeadersHint'))}
                                </p>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-33">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-34">
                                      {ui.list($.form.forwarded_client_ip_headers, (header) => (
                                        <span
                                          key={header}
                                          data-s-69ebd0059=""
                                          data-testid="forwarded-client-ip-header-tag"
                                          className="views-admin-settings-view__text-8"
                                        >
                                          {<span data-s-69ebd0059="">{ui.text(header)}</span>}
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                className: 'views-admin-settings-view__action-11',
                                                'aria-label': $.t(
                                                  'admin.settings.apiKeyAcl.removeForwardedClientIpHeader',
                                                  {
                                                    header,
                                                  },
                                                ),
                                                onClick: () => {
                                                  $.removeForwardedClientIpHeader(header)
                                                },
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    name: 'x',
                                                    size: 'xs',
                                                    className: 'views-admin-settings-view__icon-4',
                                                    strokeWidth: 2,
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </span>
                                      ))}
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-35"
                                        >
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  id: 'forwarded-client-ip-headers',
                                                  'data-testid': 'forwarded-client-ip-headers-input',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-4',
                                                  placeholder: $.t(
                                                    'admin.settings.apiKeyAcl.forwardedClientIpHeadersPlaceholder',
                                                  ),
                                                  onKeyDown: $.handleForwardedClientIpHeaderKeydown,
                                                  onBlur: $.commitForwardedClientIpHeaderDraft,
                                                  onPaste: $.handleForwardedClientIpHeaderPaste,
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.forwardedClientIpHeaderDraft,
                                                  ($next: any) => {
                                                    $.forwardedClientIpHeaderDraft = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-11">
                                  {ui.text($.t('admin.settings.apiKeyAcl.forwardedClientIpHeadersRiskHint'))}
                                </p>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'registration'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-14">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    name: 'shield',
                                    size: 'md',
                                    className: 'views-admin-settings-view__icon-5',
                                  })}
                                />
                              }
                              {
                                <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                  {ui.text($.t('admin.settings.panelRateLimit.title'))}
                                </h2>
                              }
                            </div>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.panelRateLimit.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-15 card-body">
                          {$.panelRateLimitLoading ? (
                            <LoadingState variant="section" />
                          ) : (
                            <>
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-39">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-7">
                                      {
                                        <Icon
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            name: 'infoCircle',
                                            size: 'md',
                                            className: 'views-admin-settings-view__icon-6',
                                          })}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-15"
                                        >
                                          {ui.text($.t('admin.settings.panelRateLimit.proxySafeNote'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-2"
                                        >
                                          {ui.text($.t('admin.settings.panelRateLimit.enabled'))}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.panelRateLimit.enabledHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        modelValue: $.panelRateLimitForm.enabled,
                                        onUpdateModelValue: ($next: any) => {
                                          $.panelRateLimitForm.enabled = $next
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {$.panelRateLimitForm.enabled ? (
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-40">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-41">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.userRpm'))}
                                            </label>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'panel-rate-limit-user-rpm',
                                                      type: 'number',
                                                      min: '0',
                                                      max: '100000',
                                                      className: 'views-admin-settings-view__field input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'number',
                                                      $.panelRateLimitForm.user_rpm,
                                                      ($next: any) => {
                                                        $.panelRateLimitForm.user_rpm = $next
                                                      },
                                                      ['number'],
                                                      undefined,
                                                    ),
                                                  )}
                                                />
                                              }
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text($.t('admin.settings.panelRateLimit.perMinute'))}
                                                </span>
                                              }
                                            </div>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.userRpmHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.heavyRpm'))}
                                            </label>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'number',
                                                      min: '0',
                                                      max: '100000',
                                                      className: 'views-admin-settings-view__field input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'number',
                                                      $.panelRateLimitForm.heavy_rpm,
                                                      ($next: any) => {
                                                        $.panelRateLimitForm.heavy_rpm = $next
                                                      },
                                                      ['number'],
                                                      undefined,
                                                    ),
                                                  )}
                                                />
                                              }
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text($.t('admin.settings.panelRateLimit.perMinute'))}
                                                </span>
                                              }
                                            </div>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.heavyRpmHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.publicIpRpm'))}
                                            </label>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'number',
                                                      min: '0',
                                                      max: '100000',
                                                      className: 'views-admin-settings-view__field input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'number',
                                                      $.panelRateLimitForm.public_ip_rpm,
                                                      ($next: any) => {
                                                        $.panelRateLimitForm.public_ip_rpm = $next
                                                      },
                                                      ['number'],
                                                      undefined,
                                                    ),
                                                  )}
                                                />
                                              }
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text($.t('admin.settings.panelRateLimit.perMinute'))}
                                                </span>
                                              }
                                            </div>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.publicIpRpmHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.exemptAdmin'))}
                                            </label>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-5"
                                            >
                                              {ui.text($.t('admin.settings.panelRateLimit.exemptAdminHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            modelValue: $.panelRateLimitForm.exempt_admin,
                                            onUpdateModelValue: ($next: any) => {
                                              $.panelRateLimitForm.exempt_admin = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                </div>
                              ) : null}
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-17">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        size: 'sm',
                                        'aria-busy': $.panelRateLimitSaving,
                                        type: 'button',
                                        'data-testid': 'panel-rate-limit-save',
                                        onClick: $.savePanelRateLimitSettings,
                                        disabled: $.panelRateLimitSaving,
                                        className: '',
                                      })}
                                    >
                                      {
                                        <LoadingButtonContent
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            loading: $.panelRateLimitSaving,
                                            loadingText: $.t('common.saving'),
                                          })}
                                        >
                                          {ui.text($.t('common.save'))}
                                        </LoadingButtonContent>
                                      }
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </>
                          )}
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'registration'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.captcha.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.captcha.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-15 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.captcha.enable'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.captcha.enableHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    'data-testid': 'captcha-enabled-toggle',
                                    modelValue: $.captchaMasterEnabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.captchaMasterEnabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.captchaMasterEnabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-42">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.captcha.provider'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-43">
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            'data-testid': 'captcha-provider-turnstile',
                                            className: [
                                              'views-admin-settings-view__action-12',
                                              $.captchaProviderSelection === 'turnstile'
                                                ? 'views-admin-settings-view__action-34'
                                                : 'views-admin-settings-view__action-35',
                                            ],
                                            onClick: () => {
                                              $.selectCaptchaProvider('turnstile')
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.captcha.providerTurnstile'))}
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            'data-testid': 'captcha-provider-tencent',
                                            className: [
                                              'views-admin-settings-view__action-12',
                                              $.captchaProviderSelection === 'tencent'
                                                ? 'views-admin-settings-view__action-34'
                                                : 'views-admin-settings-view__action-35',
                                            ],
                                            onClick: () => {
                                              $.selectCaptchaProvider('tencent')
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.captcha.providerTencent'))}
                                        </LiquidButton>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            'data-testid': 'captcha-provider-aliyun',
                                            className: [
                                              'views-admin-settings-view__action-12',
                                              $.captchaProviderSelection === 'aliyun'
                                                ? 'views-admin-settings-view__action-34'
                                                : 'views-admin-settings-view__action-35',
                                            ],
                                            onClick: () => {
                                              $.selectCaptchaProvider('aliyun')
                                            },
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.captcha.providerAliyun'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {$.captchaProviderSelection === 'turnstile' ? (
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-44">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.turnstile.siteKey'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: '0x4AAAAAAA...',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.turnstile_site_key,
                                              ($next: any) => {
                                                $.form.turnstile_site_key = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.turnstile.siteKeyHint'))}{' '}
                                          {
                                            <a
                                              {...ui.dom({
                                                'data-s-69ebd0059': '',
                                                href: 'https://dash.cloudflare.com/',
                                                target: '_blank',
                                                className: 'views-admin-settings-view__link',
                                              })}
                                            >
                                              {ui.text($.t('admin.settings.turnstile.cloudflareDashboard'))}
                                            </a>
                                          }
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.turnstile.secretKey'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput passwordToggle={false}
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'password',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: '0x4AAAAAAA...',
                                            },
                                            ui.control(
                                              'input',
                                              'password',
                                              $.form.turnstile_secret_key,
                                              ($next: any) => {
                                                $.form.turnstile_secret_key = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text(
                                            $.form.turnstile_secret_key_configured
                                              ? $.t('admin.settings.turnstile.secretKeyConfiguredHint')
                                              : $.t('admin.settings.turnstile.secretKeyHint'),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              ) : $.captchaProviderSelection === 'tencent' ? (
                                <div data-s-69ebd0059="">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-45">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.tencentCaptcha.region'))}
                                        </label>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-46"
                                        >
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                'data-testid': 'tencent-captcha-region-cn',
                                                className: [
                                                  'views-admin-settings-view__action-13',
                                                  $.form.tencent_captcha_region !== 'intl'
                                                    ? 'views-admin-settings-view__action-34'
                                                    : 'views-admin-settings-view__action-35',
                                                ],
                                                onClick: () => {
                                                  $.form.tencent_captcha_region = 'cn'
                                                },
                                              })}
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.regionCn'))}
                                            </LiquidButton>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                'data-testid': 'tencent-captcha-region-intl',
                                                className: [
                                                  'views-admin-settings-view__action-13',
                                                  $.form.tencent_captcha_region === 'intl'
                                                    ? 'views-admin-settings-view__action-34'
                                                    : 'views-admin-settings-view__action-35',
                                                ],
                                                onClick: () => {
                                                  $.form.tencent_captcha_region = 'intl'
                                                },
                                              })}
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.regionIntl'))}
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.tencentCaptcha.regionHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-47">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-48"
                                        >
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__heading-2"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.tencentCaptcha.appCredentialsTitle'),
                                              )}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-16"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.tencentCaptcha.appCredentialsHint'),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.appId'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  inputMode: 'numeric',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: '123456789',
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.form.tencent_captcha_app_id,
                                                  ($next: any) => {
                                                    $.form.tencent_captcha_app_id = $next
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
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.appSecretKey'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput passwordToggle={false}
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'password',
                                                  autoComplete: 'new-password',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: $.t(
                                                    'admin.settings.tencentCaptcha.keepExisting',
                                                  ),
                                                },
                                                ui.control(
                                                  'input',
                                                  'password',
                                                  $.form.tencent_captcha_app_secret_key,
                                                  ($next: any) => {
                                                    $.form.tencent_captcha_app_secret_key = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text(
                                                $.form.tencent_captcha_app_secret_key_configured
                                                  ? $.t('admin.settings.tencentCaptcha.configured')
                                                  : $.t('admin.settings.tencentCaptcha.required'),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-49"
                                        >
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__heading-2"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.tencentCaptcha.cloudCredentialsTitle'),
                                              )}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-16"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.tencentCaptcha.cloudCredentialsHint'),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.cloudSecretId'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput passwordToggle={false}
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'password',
                                                  autoComplete: 'new-password',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: $.t(
                                                    'admin.settings.tencentCaptcha.keepExisting',
                                                  ),
                                                },
                                                ui.control(
                                                  'input',
                                                  'password',
                                                  $.form.tencent_captcha_cloud_secret_id,
                                                  ($next: any) => {
                                                    $.form.tencent_captcha_cloud_secret_id = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text(
                                                $.form.tencent_captcha_cloud_secret_id_configured
                                                  ? $.t('admin.settings.tencentCaptcha.configured')
                                                  : $.t('admin.settings.tencentCaptcha.required'),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.tencentCaptcha.cloudSecretKey'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput passwordToggle={false}
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'password',
                                                  autoComplete: 'new-password',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: $.t(
                                                    'admin.settings.tencentCaptcha.keepExisting',
                                                  ),
                                                },
                                                ui.control(
                                                  'input',
                                                  'password',
                                                  $.form.tencent_captcha_cloud_secret_key,
                                                  ($next: any) => {
                                                    $.form.tencent_captcha_cloud_secret_key = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text(
                                                $.form.tencent_captcha_cloud_secret_key_configured
                                                  ? $.t('admin.settings.tencentCaptcha.configured')
                                                  : $.t('admin.settings.tencentCaptcha.required'),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-17"
                                    >
                                      {ui.text($.t('admin.settings.tencentCaptcha.camPermissionHint'))}
                                    </p>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-11"
                                    >
                                      {ui.text($.t('admin.settings.tencentCaptcha.aidEncryptedHint'))}
                                    </p>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-50">
                                      {
                                        <a
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            href: $.tencentCaptchaLinks.console,
                                            target: '_blank',
                                            rel: 'noopener noreferrer',
                                            className: 'views-admin-settings-view__link',
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.tencentCaptcha.openCaptchaConsole'))}
                                        </a>
                                      }
                                      {
                                        <a
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            href: $.tencentCaptchaLinks.cloudKeys,
                                            target: '_blank',
                                            rel: 'noopener noreferrer',
                                            className: 'views-admin-settings-view__link',
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.tencentCaptcha.createCloudKeys'))}
                                        </a>
                                      }
                                      {
                                        <a
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            href: $.tencentCaptchaLinks.webDocs,
                                            target: '_blank',
                                            rel: 'noopener noreferrer',
                                            className: 'views-admin-settings-view__link',
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.tencentCaptcha.openWebDocs'))}
                                        </a>
                                      }
                                    </div>
                                  }
                                </div>
                              ) : (
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-44">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-41">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.aliyunCaptcha.region'))}
                                            </label>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-46"
                                            >
                                              {
                                                <LiquidButton
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    variant: 'ghost',
                                                    type: 'button',
                                                    className: [
                                                      'views-admin-settings-view__action-13',
                                                      $.form.aliyun_captcha_region !== 'sgp'
                                                        ? 'views-admin-settings-view__action-34'
                                                        : 'views-admin-settings-view__action-35',
                                                    ],
                                                    onClick: () => {
                                                      $.form.aliyun_captcha_region = 'cn'
                                                    },
                                                  })}
                                                >
                                                  {ui.text($.t('admin.settings.aliyunCaptcha.regionCn'))}
                                                </LiquidButton>
                                              }
                                              {
                                                <LiquidButton
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    variant: 'ghost',
                                                    type: 'button',
                                                    className: [
                                                      'views-admin-settings-view__action-13',
                                                      $.form.aliyun_captcha_region === 'sgp'
                                                        ? 'views-admin-settings-view__action-34'
                                                        : 'views-admin-settings-view__action-35',
                                                    ],
                                                    onClick: () => {
                                                      $.form.aliyun_captcha_region = 'sgp'
                                                    },
                                                  })}
                                                >
                                                  {ui.text($.t('admin.settings.aliyunCaptcha.regionSgp'))}
                                                </LiquidButton>
                                              }
                                            </div>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text($.t('admin.settings.aliyunCaptcha.regionHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.aliyunCaptcha.prefix'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: '14xxxxx',
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.form.aliyun_captcha_prefix,
                                                  ($next: any) => {
                                                    $.form.aliyun_captcha_prefix = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-6"
                                            >
                                              {ui.text($.t('admin.settings.aliyunCaptcha.prefixHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.aliyunCaptcha.sceneId'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: '1cxxxxxx',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.aliyun_captcha_scene_id,
                                              ($next: any) => {
                                                $.form.aliyun_captcha_scene_id = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.aliyunCaptcha.sceneIdHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.aliyunCaptcha.accessKeyId'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: 'LTAI...',
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.aliyun_captcha_access_key_id,
                                              ($next: any) => {
                                                $.form.aliyun_captcha_access_key_id = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.aliyunCaptcha.accessKeyIdHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.aliyunCaptcha.accessKeySecret'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput passwordToggle={false}
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'password',
                                              autoComplete: 'new-password',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: '••••••••',
                                            },
                                            ui.control(
                                              'input',
                                              'password',
                                              $.form.aliyun_captcha_access_key_secret,
                                              ($next: any) => {
                                                $.form.aliyun_captcha_access_key_secret = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text(
                                            $.form.aliyun_captcha_access_key_secret_configured
                                              ? $.t(
                                                  'admin.settings.aliyunCaptcha.accessKeySecretConfiguredHint',
                                                )
                                              : $.t('admin.settings.aliyunCaptcha.accessKeySecretHint'),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              )}
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                  {$.activeTopic === 'login' && (
                    <div className="grid min-w-0 items-start gap-4 xl:grid-cols-2">
                      {(['google', 'github'] as const).map(provider => {
                        const google = provider === 'google'
                        const title = google ? 'Google' : 'GitHub'
                        const enabled = `${provider}_oauth_enabled` as const
                        const client = `${provider}_oauth_client_id` as const
                        const secret = `${provider}_oauth_client_secret` as const
                        const callback = `${provider}_oauth_redirect_url` as const
                        const frontend = `${provider}_oauth_frontend_redirect_url` as const
                        const suggested = google ? $.googleOAuthRedirectUrlSuggestion : $.githubOAuthRedirectUrlSuggestion
                        const configured = $.form[`${provider}_oauth_client_secret_configured` as const]
                        return (
                          <LiquidCard key={provider} glass={false} className="min-w-0 gap-4 p-5">
                            <div className="flex items-center justify-between gap-4">
                              <h2 className="text-base font-semibold">{title}</h2>
                              <LiquidSwitch checked={$.form[enabled]} className="shrink-0" aria-label={title}
                                onCheckedChange={value => {
                                  $.form[enabled] = value
                                  if (value && !$.form[callback] && suggested) $.form[callback] = suggested
                                }} />
                            </div>
                            <p className="text-sm text-muted-foreground">
                              {google
                                ? $.localText('已有用户请先在个人资料中绑定 Google 账号。', 'Existing users must link Google in their profile before signing in.')
                                : $.localText('需要 read:user 和 user:email 权限。', 'Requires read:user and user:email permissions.')}
                            </p>
                            {$.form[enabled] && (
                              <div className="grid min-w-0 gap-4 border-t pt-4">
                                <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                                  <a href={google ? 'https://console.cloud.google.com/auth/clients' : 'https://github.com/settings/developers'}
                                    className="text-primary hover:underline" target="_blank" rel="noopener noreferrer">
                                    {google ? 'Google Cloud Console' : 'GitHub OAuth Apps'}
                                  </a>
                                  {google && <span className="text-xs text-muted-foreground">openid email profile</span>}
                                </div>
                                <div className="space-y-1.5">
                                  <LiquidLabel htmlFor={client}>Client ID</LiquidLabel>
                                  <LiquidInput id={client} autoComplete="off" value={$.form[client]}
                                    onChange={event => { $.form[client] = event.currentTarget.value }} />
                                </div>
                                <div className="space-y-1.5">
                                  <LiquidLabel htmlFor={secret}>Client Secret</LiquidLabel>
                                  <LiquidInput id={secret} type="password" autoComplete="new-password" value={$.form[secret]}
                                    placeholder={configured ? $.localText('已配置，留空保留原密钥', 'Leave blank to keep the current secret') : ''}
                                    onChange={event => { $.form[secret] = event.currentTarget.value }} />
                                </div>
                                <div className="min-w-0 space-y-1.5">
                                  <div className="flex flex-wrap items-center justify-between gap-2">
                                    <LiquidLabel htmlFor={callback}>{$.localText('后端回调地址', 'Backend callback URL')}</LiquidLabel>
                                    <LiquidButton type="button" variant="outline" size="sm" disabled={!suggested}
                                      onClick={() => { void $.setAndCopyEmailOAuthRedirectUrl(provider) }}>
                                      {$.localText('生成并复制', 'Generate and copy')}
                                    </LiquidButton>
                                  </div>
                                  <LiquidInput id={callback} type="url" spellCheck={false} value={$.form[callback]} placeholder={suggested}
                                    onChange={event => { $.form[callback] = event.currentTarget.value }} />
                                  <p className="text-xs text-muted-foreground">
                                    {$.localText('须与授权应用登记的回调地址完全一致。', 'Must match the redirect URI registered for this application.')}
                                  </p>
                                </div>
                                <div className="space-y-1.5">
                                  <LiquidLabel htmlFor={frontend}>{$.localText('前端回跳地址', 'Frontend callback URL')}</LiquidLabel>
                                  <LiquidInput id={frontend} spellCheck={false} value={$.form[frontend]} placeholder="/auth/oauth/callback"
                                    onChange={event => { $.form[frontend] = event.currentTarget.value }} />
                                </div>
                              </div>
                            )}
                          </LiquidCard>
                        )
                      })}
                    </div>
                  )}
                </div>
              ) : null}
              {$.isTabVisible('users') ? (
                <div
                  {...ui.dom({
                    'data-s-69ebd0059': '',
                    hidden: !($.activeTopic === 'defaults'),
                    className: 'views-admin-settings-view__form',
                  })}
                >
                  {
                    <div data-s-69ebd0059="" className="card">
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.defaults.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.defaults.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-52 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-47">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.defaults.defaultBalance'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          step: '0.01',
                                          min: '0',
                                          className: 'input',
                                          placeholder: '0.00',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.default_balance,
                                          ($next: any) => {
                                            $.form.default_balance = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-6"
                                    >
                                      {ui.text($.t('admin.settings.defaults.defaultBalanceHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.defaults.defaultConcurrency'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          min: '1',
                                          className: 'input',
                                          placeholder: '1',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.default_concurrency,
                                          ($next: any) => {
                                            $.form.default_concurrency = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-6"
                                    >
                                      {ui.text($.t('admin.settings.defaults.defaultConcurrencyHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.defaults.defaultUserRpmLimit'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          min: '0',
                                          step: '1',
                                          className: 'input',
                                          placeholder: '0',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.default_user_rpm_limit,
                                          ($next: any) => {
                                            $.form.default_user_rpm_limit = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-6"
                                    >
                                      {ui.text($.t('admin.settings.defaults.defaultUserRpmLimitHint'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-72">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.defaults.defaultPlatformQuotas'))}
                                    </label>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.defaults.defaultPlatformQuotasHint'))}
                                    </p>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-20"
                                    >
                                      {ui.text($.t('admin.settings.defaults.platformQuotaNotice'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-73">
                                  {
                                    <table data-s-69ebd0059="" className="views-admin-settings-view__table">
                                      {
                                        <thead data-s-69ebd0059="">
                                          {
                                            <tr
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__row"
                                            >
                                              {
                                                <th
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__heading-3"
                                                >
                                                  {ui.text($.t('admin.settings.platformQuota.platform'))}
                                                </th>
                                              }
                                              {
                                                <th
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__heading-3"
                                                >
                                                  {ui.text($.t('admin.settings.platformQuota.daily'))}
                                                </th>
                                              }
                                              {
                                                <th
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__heading-3"
                                                >
                                                  {ui.text($.t('admin.settings.platformQuota.weekly'))}
                                                </th>
                                              }
                                              {
                                                <th
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__heading-4"
                                                >
                                                  {ui.text($.t('admin.settings.platformQuota.monthly'))}
                                                </th>
                                              }
                                            </tr>
                                          }
                                        </thead>
                                      }
                                      {
                                        <tbody
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-62"
                                        >
                                          {ui.list(['openai'] as const, (p) => (
                                            <tr
                                              key={p}
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__row-2"
                                            >
                                              {
                                                <td
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__cell"
                                                >
                                                  {
                                                    <span
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__text-11"
                                                    >
                                                      {ui.text(p)}
                                                    </span>
                                                  }
                                                </td>
                                              }
                                              {
                                                <td
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__cell"
                                                >
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'number',
                                                          step: '0.01',
                                                          min: '0',
                                                          className:
                                                            'views-admin-settings-view__field-10 input',
                                                          placeholder: $.t(
                                                            'admin.settings.platformQuota.placeholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'number',
                                                          $.form.default_platform_quotas[p]!.daily,
                                                          ($next: any) => {
                                                            $.form.default_platform_quotas[p]!.daily = $next
                                                          },
                                                          ['number'],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </td>
                                              }
                                              {
                                                <td
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__cell"
                                                >
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'number',
                                                          step: '0.01',
                                                          min: '0',
                                                          className:
                                                            'views-admin-settings-view__field-10 input',
                                                          placeholder: $.t(
                                                            'admin.settings.platformQuota.placeholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'number',
                                                          $.form.default_platform_quotas[p]!.weekly,
                                                          ($next: any) => {
                                                            $.form.default_platform_quotas[p]!.weekly = $next
                                                          },
                                                          ['number'],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
                                                </td>
                                              }
                                              {
                                                <td
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__cell-2"
                                                >
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'number',
                                                          step: '0.01',
                                                          min: '0',
                                                          className:
                                                            'views-admin-settings-view__field-10 input',
                                                          placeholder: $.t(
                                                            'admin.settings.platformQuota.placeholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'number',
                                                          $.form.default_platform_quotas[p]!.monthly,
                                                          ($next: any) => {
                                                            $.form.default_platform_quotas[p]!.monthly = $next
                                                          },
                                                          ['number'],
                                                          undefined,
                                                        ),
                                                      )}
                                                    />
                                                  }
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
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-69ebd0059="" className="card">
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.authSourceDefaults.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.authSourceDefaults.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-52 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-11">
                              {ui.list($.authSourceDefaultsMeta, (authSource) => (
                                <div
                                  key={authSource.source}
                                  data-s-69ebd0059=""
                                  className="views-admin-settings-view__panel-74"
                                >
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-38">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text(authSource.title)}
                                            </div>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description"
                                            >
                                              {ui.text(authSource.description)}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            'data-testid': `auth-source-${authSource.source}-enabled`,
                                            modelValue:
                                              $.authSourceDefaults[authSource.source].grant_on_signup,
                                            onUpdateModelValue: ($next: any) => {
                                              $.authSourceDefaults[authSource.source].grant_on_signup = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {$.authSourceDefaults[authSource.source].grant_on_signup ? (
                                    <div
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        'data-testid': `auth-source-${authSource.source}-panel`,
                                        className: 'views-admin-settings-view__panel-75',
                                      })}
                                    >
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.authSourceDefaults.enabledHint'))}
                                        </p>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-76"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {ui.text($.t('admin.settings.defaults.defaultBalance'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'number',
                                                      step: '0.01',
                                                      min: '0',
                                                      className: 'input',
                                                      placeholder: '0.00',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'number',
                                                      $.authSourceDefaults[authSource.source].balance,
                                                      ($next: any) => {
                                                        $.authSourceDefaults[authSource.source].balance =
                                                          $next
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
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {ui.text($.t('admin.settings.defaults.defaultConcurrency'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'number',
                                                      min: '1',
                                                      className: 'input',
                                                      placeholder: '5',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'number',
                                                      $.authSourceDefaults[authSource.source].concurrency,
                                                      ($next: any) => {
                                                        $.authSourceDefaults[authSource.source].concurrency =
                                                          $next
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
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-67"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text(
                                                    $.t(
                                                      'admin.settings.authSourceDefaults.grantOnFirstBindLabel',
                                                    ),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-21"
                                                >
                                                  {ui.text(
                                                    $.t(
                                                      'admin.settings.authSourceDefaults.grantOnFirstBindHint',
                                                    ),
                                                  )}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <Toggle
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                modelValue:
                                                  $.authSourceDefaults[authSource.source].grant_on_first_bind,
                                                onUpdateModelValue: ($next: any) => {
                                                  $.authSourceDefaults[
                                                    authSource.source
                                                  ].grant_on_first_bind = $next
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-32"
                                        >
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-72"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text(
                                                    $.t(
                                                      'admin.settings.authSourceDefaults.platformQuotasOverride',
                                                    ),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-21"
                                                >
                                                  {ui.text(
                                                    $.t(
                                                      'admin.settings.authSourceDefaults.platformQuotasOverrideHint',
                                                    ),
                                                  )}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-73"
                                            >
                                              {
                                                <table
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__table"
                                                >
                                                  {
                                                    <thead data-s-69ebd0059="">
                                                      {
                                                        <tr
                                                          data-s-69ebd0059=""
                                                          className="views-admin-settings-view__row"
                                                        >
                                                          {
                                                            <th
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__heading-3"
                                                            >
                                                              {ui.text(
                                                                $.t('admin.settings.platformQuota.platform'),
                                                              )}
                                                            </th>
                                                          }
                                                          {
                                                            <th
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__heading-3"
                                                            >
                                                              {ui.text(
                                                                $.t('admin.settings.platformQuota.daily'),
                                                              )}
                                                            </th>
                                                          }
                                                          {
                                                            <th
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__heading-3"
                                                            >
                                                              {ui.text(
                                                                $.t('admin.settings.platformQuota.weekly'),
                                                              )}
                                                            </th>
                                                          }
                                                          {
                                                            <th
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__heading-4"
                                                            >
                                                              {ui.text(
                                                                $.t('admin.settings.platformQuota.monthly'),
                                                              )}
                                                            </th>
                                                          }
                                                        </tr>
                                                      }
                                                    </thead>
                                                  }
                                                  {
                                                    <tbody data-s-69ebd0059="">
                                                      {ui.list(['openai'] as const, (p) => (
                                                        <tr
                                                          key={`${authSource.source}-pq-${p}`}
                                                          data-s-69ebd0059=""
                                                          className="views-admin-settings-view__row-2"
                                                        >
                                                          {
                                                            <td
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__cell"
                                                            >
                                                              {
                                                                <span
                                                                  data-s-69ebd0059=""
                                                                  className="views-admin-settings-view__text-11"
                                                                >
                                                                  {ui.text(p)}
                                                                </span>
                                                              }
                                                            </td>
                                                          }
                                                          {
                                                            <td
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__cell"
                                                            >
                                                              {
                                                                <LiquidInput
                                                                  {...ui.dom(
                                                                    {
                                                                      'data-s-69ebd0059': '',
                                                                      type: 'number',
                                                                      step: '0.01',
                                                                      min: '0',
                                                                      className:
                                                                        'views-admin-settings-view__field-10 input',
                                                                      placeholder: $.t(
                                                                        'admin.settings.platformQuota.placeholder',
                                                                      ),
                                                                    },
                                                                    ui.control(
                                                                      'input',
                                                                      'number',
                                                                      $.authSourceDefaults[authSource.source]
                                                                        .platform_quotas[p]!.daily,
                                                                      ($next: any) => {
                                                                        $.authSourceDefaults[
                                                                          authSource.source
                                                                        ].platform_quotas[p]!.daily = $next
                                                                      },
                                                                      ['number'],
                                                                      undefined,
                                                                    ),
                                                                  )}
                                                                />
                                                              }
                                                            </td>
                                                          }
                                                          {
                                                            <td
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__cell"
                                                            >
                                                              {
                                                                <LiquidInput
                                                                  {...ui.dom(
                                                                    {
                                                                      'data-s-69ebd0059': '',
                                                                      type: 'number',
                                                                      step: '0.01',
                                                                      min: '0',
                                                                      className:
                                                                        'views-admin-settings-view__field-10 input',
                                                                      placeholder: $.t(
                                                                        'admin.settings.platformQuota.placeholder',
                                                                      ),
                                                                    },
                                                                    ui.control(
                                                                      'input',
                                                                      'number',
                                                                      $.authSourceDefaults[authSource.source]
                                                                        .platform_quotas[p]!.weekly,
                                                                      ($next: any) => {
                                                                        $.authSourceDefaults[
                                                                          authSource.source
                                                                        ].platform_quotas[p]!.weekly = $next
                                                                      },
                                                                      ['number'],
                                                                      undefined,
                                                                    ),
                                                                  )}
                                                                />
                                                              }
                                                            </td>
                                                          }
                                                          {
                                                            <td
                                                              data-s-69ebd0059=""
                                                              className="views-admin-settings-view__cell-2"
                                                            >
                                                              {
                                                                <LiquidInput
                                                                  {...ui.dom(
                                                                    {
                                                                      'data-s-69ebd0059': '',
                                                                      type: 'number',
                                                                      step: '0.01',
                                                                      min: '0',
                                                                      className:
                                                                        'views-admin-settings-view__field-10 input',
                                                                      placeholder: $.t(
                                                                        'admin.settings.platformQuota.placeholder',
                                                                      ),
                                                                    },
                                                                    ui.control(
                                                                      'input',
                                                                      'number',
                                                                      $.authSourceDefaults[authSource.source]
                                                                        .platform_quotas[p]!.monthly,
                                                                      ($next: any) => {
                                                                        $.authSourceDefaults[
                                                                          authSource.source
                                                                        ].platform_quotas[p]!.monthly = $next
                                                                      },
                                                                      ['number'],
                                                                      undefined,
                                                                    ),
                                                                  )}
                                                                />
                                                              }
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
                                    </div>
                                  ) : null}
                                </div>
                              ))}
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.isTabVisible('general') ? (
                <PlatformSettings
                  form={form}
                  topic={$.activeTopic}
                  pageSizes={$.tablePageSizeOptionsInput}
                  onPageSizesChange={value => { tablePageSizeOptionsInput.value = value }}
                  onEdit={() => { lastSavedSection.value = null }}
                />
              ) : null}
              {$.isTabVisible('payment') ? (
                <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                  {
                    <div data-s-69ebd0059="" className="card">
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.payment.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.payment.description'))}{' '}
                              {
                                <a
                                  {...ui.dom({
                                    'data-s-69ebd0059': '',
                                    href: $.paymentGuideHref,
                                    target: '_blank',
                                    rel: 'noopener noreferrer',
                                    className: 'ml-2 inline-flex items-center text-primary hover:underline dark:text-blue-400',
                                  })}
                                >
                                  {
                                    <svg
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__icon-8"
                                      fill="none"
                                      stroke="currentColor"
                                      viewBox="0 0 24 24"
                                    >
                                      {
                                        <path
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            strokeLinecap: 'round',
                                            strokeLinejoin: 'round',
                                            strokeWidth: '2',
                                            d: 'M10 6H6a2 2 0 00-2 2v10a2 2 0 002 2h10a2 2 0 002-2v-4M14 4h6m0 0v6m0-6L10 14',
                                          })}
                                        />
                                      }
                                    </svg>
                                  }{' '}
                                  {ui.text($.t('admin.settings.payment.configGuide'))}
                                </a>
                              }
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-5 card-body">
                          {
                            <div
                              {...ui.dom({
                                'data-s-69ebd0059': '',
                                hidden: !($.activeTopic === 'display'),
                                className: 'views-admin-settings-view__panel-139',
                              })}
                            >
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.productNamePrefix'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: 'EasySub2api',
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.payment_product_name_prefix,
                                          ($next: any) => {
                                            $.form.payment_product_name_prefix = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.productNameSuffix'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: 'CNY',
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.payment_product_name_suffix,
                                          ($next: any) => {
                                            $.form.payment_product_name_suffix = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.preview'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-140">
                                      {ui.text(
                                        ($.form.payment_product_name_prefix || 'EasySub2api') +
                                          ' 100 ' +
                                          ($.form.payment_product_name_suffix || 'CNY'),
                                      )}
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div hidden={$.activeTopic !== 'rates'} className="payment-fields">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.minAmount'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        value: $.form.payment_min_amount || '',
                                        onInput: ($event: any) => {
                                          $.form.payment_min_amount =
                                            parseFloat(($event.target as HTMLInputElement).value) || 0
                                        },
                                        type: 'number',
                                        step: '0.01',
                                        min: '0',
                                        className: 'input',
                                        placeholder: $.t('admin.settings.payment.noLimit'),
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.maxAmount'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        value: $.form.payment_max_amount || '',
                                        onInput: ($event: any) => {
                                          $.form.payment_max_amount =
                                            parseFloat(($event.target as HTMLInputElement).value) || 0
                                        },
                                        type: 'number',
                                        step: '0.01',
                                        min: '0',
                                        className: 'input',
                                        placeholder: $.t('admin.settings.payment.noLimit'),
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.dailyLimit'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        value: $.form.payment_daily_limit || '',
                                        onInput: ($event: any) => {
                                          $.form.payment_daily_limit =
                                            parseFloat(($event.target as HTMLInputElement).value) || 0
                                        },
                                        type: 'number',
                                        step: '0.01',
                                        min: '0',
                                        className: 'input',
                                        placeholder: $.t('admin.settings.payment.noLimit'),
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.pointsConversion'))}
                                    </label>
                                  }
                                  {
                                    <div className="payment-fixed-contract" data-testid="payment-points-conversion">
                                      <strong>1 RMB</strong>
                                      <Icon name="arrowRight" size="sm" />
                                      <strong>{$.t('admin.settings.payment.onePlatformPoint')}</strong>
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-25"
                                    >
                                      {ui.text($.t('admin.settings.payment.pointsConversionHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div
                                  data-s-69ebd0059=""
                                  className="payment-bonus-tiers"
                                  data-testid="payment-recharge-bonus-tiers"
                                >
                                  {
                                    <div data-s-69ebd0059="" className="payment-bonus-tiers__header">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label data-s-69ebd0059="" className="input-label">
                                              {ui.text($.t('admin.settings.payment.bonusTiers'))}
                                            </label>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-25"
                                            >
                                              {ui.text($.t('admin.settings.payment.bonusTiersHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'outline',
                                            type: 'button',
                                            className: '',
                                            'data-testid': 'add-recharge-bonus-tier',
                                            onClick: $.addRechargeBonusTier,
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                name: 'plus',
                                                size: 'sm',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.t('admin.settings.payment.addBonusTier'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {$.form.payment_recharge_bonus_tiers.length === 0 ? (
                                    <p data-s-69ebd0059="" className="payment-bonus-tiers__empty">
                                      {ui.text($.t('admin.settings.payment.noBonusTiers'))}
                                    </p>
                                  ) : (
                                    <div data-s-69ebd0059="" className="payment-bonus-tiers__rows">
                                      {ui.list($.form.payment_recharge_bonus_tiers, (tier, index) => (
                                        <div
                                          key={index}
                                          data-s-69ebd0059=""
                                          className="payment-bonus-tiers__row"
                                        >
                                          {
                                            <label data-s-69ebd0059="">
                                              {
                                                <span data-s-69ebd0059="">
                                                  {ui.text($.t('admin.settings.payment.bonusThreshold'))}
                                                </span>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom({
                                                    'data-s-69ebd0059': '',
                                                    value: tier.threshold_cny,
                                                    'data-testid': `recharge-bonus-threshold-${index}`,
                                                    type: 'number',
                                                    inputMode: 'decimal',
                                                    min: '0',
                                                    step: '0.01',
                                                    className: 'input',
                                                    onInput: ($event: any) => {
                                                      tier.threshold_cny = (
                                                        $event.target as HTMLInputElement
                                                      ).value
                                                    },
                                                  })}
                                                />
                                              }
                                            </label>
                                          }
                                          {
                                            <label data-s-69ebd0059="">
                                              {
                                                <span data-s-69ebd0059="">
                                                  {ui.text($.t('admin.settings.payment.bonusPoints'))}
                                                </span>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom({
                                                    'data-s-69ebd0059': '',
                                                    value: tier.bonus_percent,
                                                    'data-testid': `recharge-bonus-percent-${index}`,
                                                    type: 'number',
                                                    inputMode: 'decimal',
                                                    min: '0',
                                                    max: '100',
                                                    step: '0.01',
                                                    className: 'input',
                                                    onInput: ($event: any) => {
                                                      tier.bonus_percent = (
                                                        $event.target as HTMLInputElement
                                                      ).value
                                                    },
                                                  })}
                                                />
                                              }
                                            </label>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'outline',
                                                type: 'button',
                                                className: 'payment-bonus-tiers__remove',
                                                title: $.t('common.delete'),
                                                onClick: () => {
                                                  $.removeRechargeBonusTier(index)
                                                },
                                              })}
                                            >
                                              {
                                                <Icon
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    name: 'trash',
                                                    size: 'sm',
                                                  })}
                                                />
                                              }
                                            </LiquidButton>
                                          }
                                        </div>
                                      ))}
                                    </div>
                                  )}
                                  {$.invalidRechargeBonusTierRow != null ? (
                                    <p data-s-69ebd0059="" className="payment-bonus-tiers__error">
                                      {ui.text(
                                        $.t('admin.settings.payment.invalidBonusTier', {
                                          row: $.invalidRechargeBonusTierRow,
                                        }),
                                      )}
                                    </p>
                                  ) : $.duplicateRechargeBonusTierThreshold != null ? (
                                    <p data-s-69ebd0059="" className="payment-bonus-tiers__error">
                                      {ui.text(
                                        $.t('admin.settings.payment.duplicateBonusThreshold', {
                                          amount: $.duplicateRechargeBonusTierThreshold,
                                        }),
                                      )}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.rechargeFeeRate'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-103">
                                      {
                                        <LiquidInput
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            value: $.form.payment_recharge_fee_rate ?? '',
                                            onInput: ($event: any) => {
                                              $.form.payment_recharge_fee_rate = Math.min(
                                                100,
                                                Math.max(
                                                  0,
                                                  Math.round(
                                                    parseFloat(
                                                      ($event.target as HTMLInputElement).value || '0',
                                                    ) * 100,
                                                  ) / 100,
                                                ),
                                              )
                                            },
                                            type: 'number',
                                            step: '0.01',
                                            min: '0',
                                            max: '100',
                                            className: 'views-admin-settings-view__field-16 input',
                                          })}
                                        />
                                      }
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-25"
                                        >
                                          {'%'}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-25"
                                    >
                                      {ui.text($.t('admin.settings.payment.rechargeFeeRateHint'))}
                                    </p>
                                  }
                                  {(Number($.form.payment_recharge_fee_rate) || 0) > 0 ? (
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-35"
                                    >
                                      {ui.text(
                                        $.t('admin.settings.payment.rechargeFeePreview', {
                                          fee: (Number($.form.payment_recharge_fee_rate) || 0).toFixed(2),
                                        }),
                                      )}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.refundFeeRate'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-103">
                                      {
                                        <LiquidInput
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            value: $.form.payment_refund_fee_rate ?? '',
                                            onInput: ($event: any) => {
                                              $.form.payment_refund_fee_rate = Math.min(
                                                100,
                                                Math.max(
                                                  0,
                                                  Math.round(
                                                    parseFloat(
                                                      ($event.target as HTMLInputElement).value || '0',
                                                    ) * 100,
                                                  ) / 100,
                                                ),
                                              )
                                            },
                                            type: 'number',
                                            step: '0.01',
                                            min: '0',
                                            max: '100',
                                            className: 'views-admin-settings-view__field-16 input',
                                          })}
                                        />
                                      }
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-25"
                                        >
                                          {'%'}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-25"
                                    >
                                      {ui.text($.t('admin.settings.payment.refundFeeRateHint'))}
                                    </p>
                                  }
                                  {(Number($.form.payment_refund_fee_rate) || 0) > 0 ? (
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-35"
                                    >
                                      {ui.text(
                                        $.t('admin.settings.payment.refundFeePreview', {
                                          fee: (Number($.form.payment_refund_fee_rate) || 0).toFixed(2),
                                        }),
                                      )}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.orderTimeout'))}{' '}
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-20"
                                        >
                                          {'*'}
                                        </span>
                                      }
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          min: '1',
                                          className: 'input',
                                          required: true,
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.payment_order_timeout_minutes,
                                          ($next: any) => {
                                            $.form.payment_order_timeout_minutes = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-25"
                                    >
                                      {ui.text($.t('admin.settings.payment.orderTimeoutHint'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div hidden={$.activeTopic !== 'orders'} className="space-y-5">
                              <div className="payment-fields">
                                <div className="min-w-0 space-y-1.5">
                                  <label className="input-label" htmlFor="payment-max-pending">
                                    {$.t('admin.settings.payment.maxPendingOrders')}
                                  </label>
                                  <LiquidInput id="payment-max-pending" type="number" min={1}
                                    {...ui.control('input', 'number', $.form.payment_max_pending_orders,
                                      (next: number) => { $.form.payment_max_pending_orders = next }, ['number'], undefined)} />
                                </div>
                                <div className="min-w-0 space-y-1.5">
                                  <span className="input-label">{$.t('admin.settings.payment.loadBalanceStrategy')}</span>
                                  <Select {...ui.props({
                                    ariaLabel: $.t('admin.settings.payment.loadBalanceStrategy'),
                                    options: $.loadBalanceOptions,
                                    modelValue: $.form.payment_load_balance_strategy,
                                    onUpdateModelValue: (next: string) => { $.form.payment_load_balance_strategy = next },
                                  })} />
                                </div>
                              </div>
                              <div className="space-y-3 border-t border-border pt-4">
                                <label className="flex items-center justify-between gap-4 text-sm font-medium">
                                  {$.t('admin.settings.payment.cancelRateLimit')}
                                  <LiquidSwitch
                                    aria-label={$.t('admin.settings.payment.cancelRateLimit')}
                                    checked={Boolean($.form.payment_cancel_rate_limit_enabled)}
                                    onCheckedChange={(checked) => { $.form.payment_cancel_rate_limit_enabled = checked }}
                                  />
                                </label>
                                <div className="payment-fields">
                                  <div className="min-w-0 space-y-1.5">
                                    <span className="input-label">{$.t('admin.settings.payment.cancelRateLimitWindowMode')}</span>
                                    <Select {...ui.props({
                                      ariaLabel: $.t('admin.settings.payment.cancelRateLimitWindowMode'),
                                      options: $.cancelRateLimitModeOptions,
                                      disabled: !$.form.payment_cancel_rate_limit_enabled,
                                      modelValue: $.form.payment_cancel_rate_limit_window_mode || 'rolling',
                                      onUpdateModelValue: (next: string) => { $.form.payment_cancel_rate_limit_window_mode = next },
                                    })} />
                                  </div>
                                  <div className="min-w-0 space-y-1.5">
                                    <label className="input-label" htmlFor="payment-cancel-window">
                                      {$.t('admin.settings.payment.cancelRateLimitWindow')}
                                    </label>
                                    <LiquidInput id="payment-cancel-window" type="number" min={1} required
                                      disabled={!$.form.payment_cancel_rate_limit_enabled}
                                      {...ui.control('input', 'number', $.form.payment_cancel_rate_limit_window,
                                        (next: number) => { $.form.payment_cancel_rate_limit_window = next }, ['number'], undefined)} />
                                  </div>
                                  <div className="min-w-0 space-y-1.5">
                                    <span className="input-label">{$.t('admin.settings.payment.cancelRateLimitUnit')}</span>
                                    <Select {...ui.props({
                                      ariaLabel: $.t('admin.settings.payment.cancelRateLimitUnit'),
                                      options: $.cancelRateLimitUnitOptions,
                                      disabled: !$.form.payment_cancel_rate_limit_enabled,
                                      modelValue: $.form.payment_cancel_rate_limit_unit || 'day',
                                      onUpdateModelValue: (next: string) => { $.form.payment_cancel_rate_limit_unit = next },
                                    })} />
                                  </div>
                                  <div className="min-w-0 space-y-1.5">
                                    <label className="input-label" htmlFor="payment-cancel-max">
                                      {$.t('admin.settings.payment.cancelRateLimitMax')}
                                    </label>
                                    <LiquidInput id="payment-cancel-max" type="number" min={1} required
                                      disabled={!$.form.payment_cancel_rate_limit_enabled}
                                      {...ui.control('input', 'number', $.form.payment_cancel_rate_limit_max,
                                        (next: number) => { $.form.payment_cancel_rate_limit_max = next }, ['number'], undefined)} />
                                  </div>
                                </div>
                              </div>
                              <label className="flex items-center justify-between gap-4 border-t border-border pt-4">
                                <span className="min-w-0 space-y-1">
                                  <span className="block text-sm font-medium">{$.t('admin.settings.payment.alipayForceQRCode')}</span>
                                  <span className="block text-xs text-muted-foreground">{$.t('admin.settings.payment.alipayForceQRCodeHint')}</span>
                                </span>
                                <LiquidSwitch
                                  aria-label={$.t('admin.settings.payment.alipayForceQRCode')}
                                  checked={Boolean($.form.payment_alipay_force_qrcode)}
                                  onCheckedChange={(checked) => { $.form.payment_alipay_force_qrcode = checked }}
                                />
                              </label>
                              <label className="flex items-center justify-between gap-4 border-t border-border pt-4">
                                <span className="min-w-0 space-y-1">
                                  <span className="block text-sm font-medium">{$.t('admin.settings.payment.alipayMobilePrecreateDeepLink')}</span>
                                  <span className="block text-xs text-muted-foreground">{$.t('admin.settings.payment.alipayMobilePrecreateDeepLinkHint')}</span>
                                </span>
                                <LiquidSwitch
                                  aria-label={$.t('admin.settings.payment.alipayMobilePrecreateDeepLink')}
                                  checked={Boolean($.form.payment_alipay_mobile_precreate_deep_link)}
                                  onCheckedChange={(checked) => { $.form.payment_alipay_mobile_precreate_deep_link = checked }}
                                />
                              </label>
                            </div>
                          }
                          {
                            <div
                              {...ui.dom({ 'data-s-69ebd0059': '', hidden: !($.activeTopic === 'channels') })}
                            >
                              {
                                <label data-s-69ebd0059="" className="input-label">
                                  {ui.text($.t('admin.settings.payment.enabledPaymentTypes'))}
                                </label>
                              }
                              {
                                <div className="mt-1.5 flex flex-wrap gap-2">
                                  {ui.list($.allPaymentTypes, (pt) => (
                                    <LiquidButton key={pt.value} type="button" size="sm"
                                      variant={$.isPaymentTypeEnabled(pt.value) ? 'default' : 'outline'}
                                      aria-pressed={$.isPaymentTypeEnabled(pt.value)}
                                      onClick={() => $.togglePaymentType(pt.value)}>
                                      {pt.label}
                                    </LiquidButton>
                                  ))}
                                </div>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-10">
                                  {ui.text($.t('admin.settings.payment.enabledPaymentTypesHint'))}{' '}
                                  {
                                    <a
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        href: $.paymentMethodsHref,
                                        target: '_blank',
                                        rel: 'noopener noreferrer',
                                        className: 'ml-1 text-primary hover:underline dark:text-blue-400',
                                      })}
                                    >
                                      {ui.text($.t('admin.settings.payment.findProvider'))}{' '}
                                      {
                                        <svg
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__icon-9"
                                          fill="none"
                                          stroke="currentColor"
                                          viewBox="0 0 24 24"
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-69ebd0059': '',
                                                strokeLinecap: 'round',
                                                strokeLinejoin: 'round',
                                                strokeWidth: '2',
                                                d: 'M10 6H6a2 2 0 00-2 2v10a2 2 0 002 2h10a2 2 0 002-2v-4M14 4h6m0 0v6m0-6L10 14',
                                              })}
                                            />
                                          }
                                        </svg>
                                      }
                                    </a>
                                  }
                                </p>
                              }
                            </div>
                          }
                          {
                            <div
                              {...ui.dom({
                                'data-s-69ebd0059': '',
                                hidden: !($.activeTopic === 'display'),
                                className: 'views-admin-settings-view__panel-117',
                              })}
                            >
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.helpImage'))}
                                    </label>
                                  }
                                  {
                                    <ImageUpload
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        uploadLabel: $.t('admin.settings.site.uploadImage'),
                                        removeLabel: $.t('admin.settings.site.remove'),
                                        placeholder: $.t('admin.settings.payment.helpImagePlaceholder'),
                                        modelValue: $.form.payment_help_image_url,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.payment_help_image_url = $next
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.helpText'))}
                                    </label>
                                  }
                                  {
                                    <LiquidTextarea
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          rows: '3',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.payment.helpTextPlaceholder'),
                                        },
                                        ui.control(
                                          'textarea',
                                          '',
                                          $.form.payment_help_text,
                                          ($next: any) => {
                                            $.form.payment_help_text = $next
                                          },
                                          [],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div {...ui.dom({ 'data-s-69ebd0059': '', hidden: !($.activeTopic === 'channels') })}>
                      {
                        <PaymentProviderList
                          {...ui.props({
                            'data-s-69ebd0059': '',
                            providers: $.providers,
                            loading: $.providersLoading,
                            canCreate: $.hasAnyPaymentTypeEnabled,
                            enabledPaymentTypes: $.form.payment_enabled_types,
                            allPaymentTypes: $.allPaymentTypes,
                            redirectLabel: $.t('admin.settings.payment.easypayRedirect'),
                            onRefresh: $.loadProviders,
                            onCreate: $.openCreateProvider,
                            onEdit: $.openEditProvider,
                            onDelete: $.confirmDeleteProvider,
                            onToggleField: $.handleToggleField,
                            onToggleType: $.handleToggleType,
                            onReorder: $.handleReorderProviders,
                          })}
                        />
                      }
                    </div>
                  }
                  <LiquidCard glass={false} className="gap-4 p-5">
                    <div className="flex items-center justify-between gap-4">
                      <h2 className="text-base font-semibold">{$.t('admin.settings.payment.wechatMp')}</h2>
                      <LiquidSwitch checked={$.form.wechat_connect_mp_enabled} className="shrink-0"
                        aria-label={$.t('admin.settings.payment.wechatMp')}
                        onCheckedChange={value => { $.form.wechat_connect_mp_enabled = value }} />
                    </div>
                    {$.form.wechat_connect_mp_enabled && (
                      <div className="grid min-w-0 gap-4 sm:grid-cols-2">
                        <div className="space-y-1.5">
                          <LiquidLabel htmlFor="pay-mp-id">AppID</LiquidLabel>
                          <LiquidInput id="pay-mp-id" autoComplete="off" value={$.form.wechat_connect_mp_app_id}
                            onChange={event => { $.form.wechat_connect_mp_app_id = event.currentTarget.value }} />
                        </div>
                        <div className="space-y-1.5">
                          <LiquidLabel htmlFor="pay-mp-secret">AppSecret</LiquidLabel>
                          <LiquidInput id="pay-mp-secret" type="password" autoComplete="new-password"
                            value={$.form.wechat_connect_mp_app_secret}
                            placeholder={$.form.wechat_connect_mp_app_secret_configured ? '••••••••' : ''}
                            onChange={event => { $.form.wechat_connect_mp_app_secret = event.currentTarget.value }} />
                        </div>
                      </div>
                    )}
                  </LiquidCard>
                </div>
              ) : null}
              {$.isTabVisible('email') ? (
                <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                  {!$.form.email_verify_enabled ? (
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'mail'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-77 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-145">
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    name: 'mail',
                                    size: 'md',
                                    className: 'views-admin-settings-view__icon-10',
                                  })}
                                />
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h3 data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.emailTabDisabledTitle'))}
                                    </h3>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.emailTabDisabledHint'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.form.email_verify_enabled ? (
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'mail'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-146">
                          {
                            <div data-s-69ebd0059="">
                              {
                                <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                  {ui.text($.t('admin.settings.smtp.title'))}
                                </h2>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                  {ui.text($.t('admin.settings.smtp.description'))}
                                </p>
                              }
                            </div>
                          }
                          {
                            <LiquidButton
                              {...ui.props({
                                'data-s-69ebd0059': '',
                                variant: 'outline',
                                size: 'sm',
                                'aria-busy': $.testingSmtp,
                                type: 'button',
                                onClick: $.testSmtpConnection,
                                disabled: $.testingSmtp || $.loadFailed,
                                className: '',
                              })}
                            >
                              {
                                <LoadingButtonContent
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    loading: $.testingSmtp,
                                    loadingText: $.t('admin.settings.smtp.testing'),
                                  })}
                                >
                                  {ui.text($.t('admin.settings.smtp.testConnection'))}
                                </LoadingButtonContent>
                              }
                            </LiquidButton>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-52 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-47">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.host'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.smtp.hostPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.smtp_host,
                                          ($next: any) => {
                                            $.form.smtp_host = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.port'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          min: '1',
                                          max: '65535',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.smtp.portPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.smtp_port,
                                          ($next: any) => {
                                            $.form.smtp_port = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.username'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.smtp.usernamePlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.smtp_username,
                                          ($next: any) => {
                                            $.form.smtp_username = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.password'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput passwordToggle={false}
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'password',
                                          className: 'input',
                                          autoComplete: 'new-password',
                                          autoCapitalize: 'off',
                                          spellCheck: 'false',
                                          onKeyDown: () => {
                                            $.smtpPasswordManuallyEdited = true
                                          },
                                          onPaste: () => {
                                            $.smtpPasswordManuallyEdited = true
                                          },
                                          placeholder: $.form.smtp_password_configured
                                            ? $.t('admin.settings.smtp.passwordConfiguredPlaceholder')
                                            : $.t('admin.settings.smtp.passwordPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'password',
                                          $.form.smtp_password,
                                          ($next: any) => {
                                            $.form.smtp_password = $next
                                          },
                                          [],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-6"
                                    >
                                      {ui.text(
                                        $.form.smtp_password_configured
                                          ? $.t('admin.settings.smtp.passwordConfiguredHint')
                                          : $.t('admin.settings.smtp.passwordHint'),
                                      )}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.fromEmail'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'email',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.smtp.fromEmailPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'email',
                                          $.form.smtp_from_email,
                                          ($next: any) => {
                                            $.form.smtp_from_email = $next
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
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.smtp.fromName'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.smtp.fromNamePlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.smtp_from_name,
                                          ($next: any) => {
                                            $.form.smtp_from_name = $next
                                          },
                                          [],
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
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-31">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.smtp.useTls'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.smtp.useTlsHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.smtp_use_tls,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.smtp_use_tls = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.form.email_verify_enabled ? (
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'mail'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.testEmail.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.testEmail.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-77 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-147">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__field-3">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.testEmail.recipientEmail'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'email',
                                          className: 'input',
                                          placeholder: $.t(
                                            'admin.settings.testEmail.recipientEmailPlaceholder',
                                          ),
                                        },
                                        ui.control(
                                          'input',
                                          'email',
                                          $.testEmailAddress,
                                          ($next: any) => {
                                            $.testEmailAddress = $next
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
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    variant: 'outline',
                                    'aria-busy': $.sendingTestEmail,
                                    type: 'button',
                                    onClick: $.sendTestEmail,
                                    disabled: $.sendingTestEmail || !$.testEmailAddress || $.loadFailed,
                                    className: '',
                                  })}
                                >
                                  {
                                    <LoadingButtonContent
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        loading: $.sendingTestEmail,
                                        loadingText: $.t('admin.settings.testEmail.sending'),
                                      })}
                                    >
                                      {ui.text($.t('admin.settings.testEmail.sendTestEmail'))}
                                    </LoadingButtonContent>
                                  }
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {
                    <div {...ui.dom({ 'data-s-69ebd0059': '', hidden: !($.activeTopic === 'mail') })}>
                      {<EmailTemplateEditor {...ui.props({ 'data-s-69ebd0059': '' })} />}
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'notices'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h3 data-s-69ebd0059="" className="views-admin-settings-view__heading-10">
                              {ui.text($.t('admin.settings.balanceNotify.title'))}
                            </h3>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.balanceNotify.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-149">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-15">
                                  {ui.text($.t('admin.settings.balanceNotify.enabled'))}
                                </label>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.balance_low_notify_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.balance_low_notify_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.balance_low_notify_enabled ? (
                            <div data-s-69ebd0059="">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                  {ui.text($.t('admin.settings.balanceNotify.threshold'))}
                                </label>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-103">
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          min: '0',
                                          step: '0.01',
                                          className: 'views-admin-settings-view__field-29 input',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.balance_low_notify_threshold,
                                          ($next: any) => {
                                            $.form.balance_low_notify_threshold = $next
                                          },
                                          ['number'],
                                          undefined,
                                        ),
                                      )}
                                    />
                                  }
                                  {
                                    <span data-s-69ebd0059="" className="views-admin-settings-view__text-26">
                                      {ui.text($.t('common.points'))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-16">
                                  {ui.text($.t('admin.settings.balanceNotify.thresholdHint'))}
                                </p>
                              }
                            </div>
                          ) : null}
                          {
                            <div data-s-69ebd0059="">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                  {ui.text($.t('admin.settings.balanceNotify.rechargeUrl'))}
                                </label>
                              }
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-69ebd0059': '',
                                      type: 'url',
                                      className: 'input',
                                      placeholder: $.currentOrigin,
                                    },
                                    ui.control(
                                      'input',
                                      'url',
                                      $.form.balance_low_notify_recharge_url,
                                      ($next: any) => {
                                        $.form.balance_low_notify_recharge_url = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-16">
                                  {ui.text($.t('admin.settings.balanceNotify.rechargeUrlHint'))}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'notices'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h3 data-s-69ebd0059="" className="views-admin-settings-view__heading-10">
                              {ui.text($.t('admin.settings.quotaNotify.title'))}
                            </h3>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.quotaNotify.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-149">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-10">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-15">
                                  {ui.text($.t('admin.settings.quotaNotify.enabled'))}
                                </label>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.account_quota_notify_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.account_quota_notify_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.account_quota_notify_enabled ? (
                            <div data-s-69ebd0059="">
                              {
                                <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                  {ui.text($.t('admin.settings.quotaNotify.emails'))}
                                </label>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-62">
                                  {ui.list($.form.account_quota_notify_emails || [], (entry, index) => (
                                    <div
                                      key={index}
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__panel-14"
                                    >
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-16"
                                        >
                                          {
                                            <LiquidCheckboxField
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                type: 'checkbox',
                                                checked: !entry.disabled,
                                                onNativeChange: () => {
                                                  entry.disabled = !entry.disabled
                                                },
                                                className: 'views-admin-settings-view__field-30',
                                              })}
                                            />
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-150 has-pseudo-indicator"
                                            />
                                          }
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'email',
                                              className: 'views-admin-settings-view__field-3 input',
                                              placeholder: $.t('admin.settings.quotaNotify.emailPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'email',
                                              entry.email,
                                              ($next: any) => {
                                                entry.email = $next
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
                                            'data-s-69ebd0059': '',
                                            variant: 'outline',
                                            onClick: () => {
                                              $.form.account_quota_notify_emails.splice(index, 1)
                                            },
                                            className:
                                              'views-admin-settings-view__action-17',
                                            type: 'button',
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                name: 'x',
                                                size: 'xs',
                                                className: 'views-admin-settings-view__icon-3',
                                              })}
                                            />
                                          }
                                        </LiquidButton>
                                      }
                                    </div>
                                  ))}
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        variant: 'outline',
                                        size: 'sm',
                                        onClick: $.addQuotaNotifyEmail,
                                        className: '',
                                        type: 'button',
                                      })}
                                    >
                                      {' + '}
                                      {ui.text($.t('admin.settings.quotaNotify.addEmail'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                              {
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-16">
                                  {ui.text($.t('admin.settings.quotaNotify.emailsHint'))}
                                </p>
                              }
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.isTabVisible('backup') ? (
                <div {...ui.dom({ 'data-s-69ebd0059': '', hidden: !($.activeTopic === 'backup') })}>
                  {<BackupSettings {...ui.props({ 'data-s-69ebd0059': '' })} />}
                </div>
              ) : null}
              </AdminPageLayout>
            </form>
          )}
          {
            <PaymentProviderDialog
              {...ui.props({
                'data-s-69ebd0059': '',
                ref: ctx.attach('providerDialogRef', providerDialogRef),
                show: $.showProviderDialog,
                saving: $.providerSaving,
                editing: $.editingProvider,
                allKeyOptions: $.providerKeyOptions,
                enabledKeyOptions: $.enabledProviderKeyOptions,
                allPaymentTypes: $.allPaymentTypes,
                redirectLabel: $.t('admin.settings.payment.easypayRedirect'),
                onClose: () => {
                  $.showProviderDialog = false
                },
                onSave: $.handleSaveProvider,
              })}
            />
          }
          {
            <ConfirmDialog
              {...ui.props({
                'data-s-69ebd0059': '',
                show: $.showDeleteProviderDialog,
                title: $.t('admin.settings.payment.deleteProvider'),
                message: $.t('admin.settings.payment.deleteProviderConfirm'),
                confirmText: $.t('common.delete'),
                danger: true,
                onConfirm: $.handleDeleteProvider,
                onCancel: () => {
                  $.showDeleteProviderDialog = false
                },
              })}
            />
          }
          {<TotpStepUpDialog {...ui.props({ 'data-s-69ebd0059': '', controller: $.settingsStepUp })} />}
        </div>
      }
    </AppLayout>
  )
})
