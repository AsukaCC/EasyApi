import type { GatewayRules } from '@/api/admin/gateway'
import { shallowRef as handleRef } from '@/ui/state'
import { LiquidButton, LiquidSwitch, LiquidInput, LiquidTextarea, LiquidCheckboxField, LiquidRadioField } from '@/components/liquid'
import LiquidTextField from '@/components/common/LiquidTextField'
import RegistrationEmailBlacklistEditor from '@/components/admin/settings/RegistrationEmailBlacklistEditor'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import LoadingState from '@/components/common/LoadingState'
import { ref, reactive, computed, onBeforeUnmount, onMounted, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useRoute } from '@/router/navigation'
import { adminAPI } from '@/api'
import {
  appendAuthSourceDefaultsToUpdateRequest,
  buildAuthSourceDefaultsState,
  normalizePlatformQuotasMap,
  sanitizePlatformQuotasMap,
  defaultWeChatConnectScopesForMode,
  deriveWeChatConnectStoredMode,
  resolveWeChatConnectModeCapabilities,
} from '@/api/admin/settings'
import type {
  AuthSourceDefaultsState,
  AuthSourceType,
  SystemSettings,
  UpdateSettingsRequest,
  DefaultPlatformQuotasMap,
  WeChatConnectMode,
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
import {
  affiliatesAPI,
  type AffiliateAdminEntry,
  type AffiliateRewardBackfillPreview,
  type AffiliateRewardBackfillRun,
  type SimpleUser as AffiliateSimpleUser,
} from '@/api/admin/affiliates'
import { extractApiErrorMessage, extractI18nErrorMessage } from '@/utils/apiError'
import { THEME_ACCENT_PRESETS } from '@/utils/themeAccent'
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
  const themeAccentPresets = THEME_ACCENT_PRESETS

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
    'general' | 'features' | 'security' | 'users' | 'payment' | 'email' | 'backup'
  type SettingsSection =
    | 'platform'
    | 'feature-affiliate'
    | 'access'
    | 'payment'
    | 'operations'

  const route = useRoute()
  const settingsSectionTabs: Record<SettingsSection, SettingsTab[]> = {
    platform: ['general'],
    'feature-affiliate': ['features'],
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

  const SETTINGS_SECTION_FIELDS: Record<SettingsSection, ReadonlySet<string>> = {
    platform: new Set([
      'site_name',
      'theme_accent',
      'site_logo',
      'site_subtitle',
      'api_base_url',
      'contact_info',
      'doc_url',
      'home_content',
      'frontend_url',
      'compact_home_enabled',
      'hide_ccs_import_button',
      'table_default_page_size',
      'table_page_size_options',
      'custom_endpoints',
      'backend_mode_enabled',
    ]),
    'feature-affiliate': new Set([
      'affiliate_rebate_rate',
      'affiliate_rebate_recipient',
      'affiliate_rebate_freeze_hours',
      'affiliate_rebate_duration_days',
      'affiliate_rebate_per_invitee_cap',
      'affiliate_transfer_validity_days',
      'affiliate_inviter_binding_reward_points',
      'affiliate_inviter_binding_reward_validity_days',
      'affiliate_invitee_binding_reward_points',
      'affiliate_invitee_binding_reward_validity_days',
      'affiliate_admin_recharge_enabled',
    ]),
    access: new Set([
      'registration_enabled',
      'email_verify_enabled',
      'registration_email_suffix_whitelist',
      'registration_email_domain_quota_enabled',
      'promo_code_enabled',
      'invitation_code_enabled',
      'password_reset_enabled',
      'frontend_url',
      'totp_enabled',
      'passkey_enabled',
      'session_binding_enabled',
      'step_up_enabled',
      'audit_log_retention_days',
      'default_balance',
      'bonus_balance_default_validity_days',
      'default_concurrency',
      'default_user_rpm_limit',
      'default_platform_quotas',
      'force_email_on_third_party_signup',
      'api_key_acl_trust_forwarded_ip',
      'forwarded_client_ip_headers',
      'turnstile_enabled',
      'turnstile_site_key',
      'turnstile_secret_key',
      'tencent_captcha_enabled',
      'tencent_captcha_app_id',
      'tencent_captcha_app_secret_key',
      'tencent_captcha_cloud_secret_id',
      'tencent_captcha_cloud_secret_key',
      'tencent_captcha_region',
      'aliyun_captcha_enabled',
      'aliyun_captcha_prefix',
      'aliyun_captcha_scene_id',
      'aliyun_captcha_access_key_id',
      'aliyun_captcha_access_key_secret',
      'aliyun_captcha_region',
      'dingtalk_connect_enabled',
      'dingtalk_connect_client_id',
      'dingtalk_connect_client_secret',
      'dingtalk_connect_redirect_url',
      'dingtalk_connect_corp_restriction_policy',
      'dingtalk_connect_internal_corp_id',
      'dingtalk_connect_bypass_registration',
      'dingtalk_connect_sync_corp_email',
      'dingtalk_connect_sync_display_name',
      'dingtalk_connect_sync_dept',
      'dingtalk_connect_sync_corp_email_attr_key',
      'dingtalk_connect_sync_display_name_attr_key',
      'dingtalk_connect_sync_dept_attr_key',
      'dingtalk_connect_sync_corp_email_attr_name',
      'dingtalk_connect_sync_display_name_attr_name',
      'dingtalk_connect_sync_dept_attr_name',
      'dingtalk_connect_scopes',
      'github_oauth_enabled',
      'github_oauth_client_id',
      'github_oauth_client_secret',
      'github_oauth_scopes',
      'google_oauth_enabled',
      'google_oauth_client_id',
      'google_oauth_client_secret',
      'google_oauth_scopes',
      'github_oauth_redirect_url',
      'github_oauth_frontend_redirect_url',
      'google_oauth_redirect_url',
      'google_oauth_frontend_redirect_url',
      'wechat_connect_enabled',
      'wechat_connect_mode',
      'wechat_connect_open_enabled',
      'wechat_connect_open_app_id',
      'wechat_connect_open_app_secret',
      'wechat_connect_mp_enabled',
      'wechat_connect_mp_app_id',
      'wechat_connect_mp_app_secret',
      'wechat_connect_mobile_enabled',
      'wechat_connect_mobile_app_id',
      'wechat_connect_mobile_app_secret',
      'wechat_connect_scopes',
      'wechat_connect_redirect_url',
      'wechat_connect_frontend_redirect_url',
      'oidc_connect_enabled',
      'oidc_connect_provider_name',
      'oidc_connect_issuer_url',
      'oidc_connect_discovery_url',
      'oidc_connect_authorize_url',
      'oidc_connect_token_url',
      'oidc_connect_userinfo_url',
      'oidc_connect_jwks_url',
      'oidc_connect_client_id',
      'oidc_connect_client_secret',
      'oidc_connect_scopes',
      'oidc_connect_redirect_url',
      'oidc_connect_frontend_redirect_url',
      'oidc_connect_token_auth_method',
      'oidc_connect_use_pkce',
      'oidc_connect_validate_id_token',
      'oidc_connect_allowed_signing_algs',
      'oidc_connect_clock_skew_seconds',
      'oidc_connect_require_email_verified',
      'oidc_connect_userinfo_email_path',
      'oidc_connect_userinfo_id_path',
      'oidc_connect_userinfo_username_path',
    ]),
    payment: new Set([
      'payment_min_amount',
      'payment_max_amount',
      'payment_daily_limit',
      'payment_order_timeout_minutes',
      'payment_max_pending_orders',
      'payment_enabled_types',
      'payment_recharge_bonus_tiers',
      'payment_recharge_fee_rate',
      'payment_refund_fee_rate',
      'payment_load_balance_strategy',
      'payment_product_name_prefix',
      'payment_product_name_suffix',
      'payment_help_image_url',
      'payment_help_text',
      'payment_cancel_rate_limit_enabled',
      'payment_cancel_rate_limit_max',
      'payment_cancel_rate_limit_window',
      'payment_cancel_rate_limit_unit',
      'payment_cancel_rate_limit_window_mode',
      'payment_alipay_force_qrcode',
      'payment_alipay_mobile_precreate_deep_link',
      'payment_visible_method_alipay_source',
      'payment_visible_method_wxpay_source',
      'payment_visible_method_alipay_enabled',
      'payment_visible_method_wxpay_enabled',
    ]),
    operations: new Set([
      'smtp_host',
      'smtp_port',
      'smtp_username',
      'smtp_password',
      'smtp_from_email',
      'smtp_from_name',
      'smtp_use_tls',
      'balance_low_notify_enabled',
      'balance_low_notify_threshold',
      'balance_low_notify_recharge_url',
      'account_quota_notify_enabled',
      'account_quota_notify_emails',
    ]),
  }

  function pickSectionPayload(
    payload: UpdateSettingsRequest,
    section: SettingsSection,
  ): UpdateSettingsRequest {
    const allowed = SETTINGS_SECTION_FIELDS[section]
    return Object.fromEntries(
      Object.entries(payload).filter(([key]) => {
        return allowed.has(key) || (section === 'access' && key.startsWith('auth_source_default_'))
      }),
    ) as UpdateSettingsRequest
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
    | 'risk_control_enabled'
    | 'ops_monitoring_enabled'
    | 'available_channels_enabled'
    | 'available_channels_user_visible'
    | 'cyber_session_block_enabled'
    | 'cyber_session_block_ttl_seconds'
    | 'wechat_connect_open_enabled'
    | 'wechat_connect_mp_enabled'
    | 'wechat_connect_mobile_enabled'
    | 'custom_menu_items'
    | 'channel_monitor_enabled'
    | 'channel_monitor_user_visible'
    | 'channel_monitor_default_interval_seconds'
    | 'payment_recharge_bonus_tiers'
  > & {
    /** Form always binds a concrete boolean (SystemSettings marks this optional). */
    smtp_password: string
    turnstile_secret_key: string
    tencent_captcha_app_secret_key: string
    tencent_captcha_cloud_secret_id: string
    tencent_captcha_cloud_secret_key: string
    aliyun_captcha_access_key_secret: string
    dingtalk_connect_client_secret: string
    wechat_connect_app_secret: string
    wechat_connect_open_app_secret: string
    wechat_connect_mp_app_secret: string
    wechat_connect_mobile_app_secret: string
    wechat_connect_open_enabled: boolean
    wechat_connect_mp_enabled: boolean
    wechat_connect_mobile_enabled: boolean
    oidc_connect_client_secret: string
    github_oauth_client_secret: string
    google_oauth_client_secret: string
    force_email_on_third_party_signup: boolean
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
    totp_enabled: false,
    totp_encryption_key_configured: false,
    passkey_enabled: false,
    passkey_configured: false,
    passkey_rp_id: '',
    passkey_rp_origins: [],
    session_binding_enabled: false,
    step_up_enabled: false,
    audit_log_retention_days: 180,
    default_balance: 0,
    bonus_balance_default_validity_days: 90,
    default_platform_quotas: normalizePlatformQuotasMap() as DefaultPlatformQuotasMap,
    affiliate_rebate_rate: 0,
    affiliate_rebate_recipient: 'inviter',
    affiliate_rebate_freeze_hours: 168,
    affiliate_transfer_validity_days: 90,
    affiliate_rebate_duration_days: 0,
    affiliate_rebate_per_invitee_cap: 0,
    affiliate_admin_recharge_enabled: false,
    affiliate_inviter_binding_reward_points: 0,
    affiliate_inviter_binding_reward_validity_days: 90,
    affiliate_invitee_binding_reward_points: 0,
    affiliate_invitee_binding_reward_validity_days: 90,
    default_concurrency: 1,
    force_email_on_third_party_signup: false,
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
    payment_balance_recharge_multiplier: 1,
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
    // DingTalk Connect OAuth 登录
    dingtalk_connect_enabled: false,
    dingtalk_connect_client_id: '',
    dingtalk_connect_client_secret: '',
    dingtalk_connect_client_secret_configured: false,
    dingtalk_connect_redirect_url: '',
    dingtalk_connect_corp_restriction_policy: 'none',
    dingtalk_connect_internal_corp_id: '',
    dingtalk_connect_bypass_registration: false,
    dingtalk_connect_sync_corp_email: false,
    dingtalk_connect_sync_display_name: false,
    dingtalk_connect_sync_dept: false,
    dingtalk_connect_sync_corp_email_attr_key: 'dingtalk_email',
    dingtalk_connect_sync_display_name_attr_key: 'dingtalk_name',
    dingtalk_connect_sync_dept_attr_key: 'dingtalk_department',
    dingtalk_connect_sync_corp_email_attr_name: localText('钉钉企业邮箱', 'DingTalk Corporate Email'),
    dingtalk_connect_sync_display_name_attr_name: localText('钉钉姓名', 'DingTalk Name'),
    dingtalk_connect_sync_dept_attr_name: localText('钉钉部门', 'DingTalk Department'),
    wechat_connect_enabled: false,
    wechat_connect_app_id: '',
    wechat_connect_app_secret: '',
    wechat_connect_app_secret_configured: false,
    wechat_connect_open_app_id: '',
    wechat_connect_open_app_secret: '',
    wechat_connect_open_app_secret_configured: false,
    wechat_connect_mp_app_id: '',
    wechat_connect_mp_app_secret: '',
    wechat_connect_mp_app_secret_configured: false,
    wechat_connect_mobile_app_id: '',
    wechat_connect_mobile_app_secret: '',
    wechat_connect_mobile_app_secret_configured: false,
    wechat_connect_open_enabled: false,
    wechat_connect_mp_enabled: false,
    wechat_connect_mobile_enabled: false,
    wechat_connect_mode: 'open',
    wechat_connect_scopes: 'snsapi_login',
    wechat_connect_redirect_url: '',
    wechat_connect_frontend_redirect_url: '/auth/wechat/callback',
    // Generic OIDC OAuth 登录
    oidc_connect_enabled: false,
    oidc_connect_provider_name: 'OIDC',
    oidc_connect_client_id: '',
    oidc_connect_client_secret: '',
    oidc_connect_client_secret_configured: false,
    oidc_connect_issuer_url: '',
    oidc_connect_discovery_url: '',
    oidc_connect_authorize_url: '',
    oidc_connect_token_url: '',
    oidc_connect_userinfo_url: '',
    oidc_connect_jwks_url: '',
    oidc_connect_scopes: 'openid email profile',
    oidc_connect_redirect_url: '',
    oidc_connect_frontend_redirect_url: '/auth/oidc/callback',
    oidc_connect_token_auth_method: 'client_secret_post',
    oidc_connect_use_pkce: false,
    oidc_connect_validate_id_token: false,
    oidc_connect_allowed_signing_algs: 'RS256,ES256,PS256',
    oidc_connect_clock_skew_seconds: 120,
    oidc_connect_require_email_verified: false,
    oidc_connect_userinfo_email_path: '',
    oidc_connect_userinfo_id_path: '',
    oidc_connect_userinfo_username_path: '',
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
    ops_realtime_monitoring_enabled: true,
    ops_query_mode_default: 'auto',
    ops_metrics_interval_seconds: 60,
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
      source: 'oidc' as AuthSourceType,
      title: t('admin.settings.authSourceDefaults.sources.oidc.title'),
      description: t('admin.settings.authSourceDefaults.sources.oidc.description'),
    },
    {
      source: 'wechat' as AuthSourceType,
      title: t('admin.settings.authSourceDefaults.sources.wechat.title'),
      description: t('admin.settings.authSourceDefaults.sources.wechat.description'),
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
    {
      source: 'dingtalk' as AuthSourceType,
      title: t('auth.dingtalkProviderName'),
      description: localText(
        '通过钉钉首次注册或首次绑定时应用。',
        'Applied on first signup or first bind through DingTalk.',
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

  const wechatRedirectUrlSuggestion = computed(() => {
    return buildApiCallbackUrl('/auth/oauth/wechat/callback')
  })

  function syncWeChatConnectMode(preferredMode?: WeChatConnectMode) {
    if (form.wechat_connect_mp_enabled && form.wechat_connect_mobile_enabled) {
      if (preferredMode === 'mobile') {
        form.wechat_connect_mp_enabled = false
      } else {
        form.wechat_connect_mobile_enabled = false
      }
    }

    const capabilities = resolveWeChatConnectModeCapabilities(
      form.wechat_connect_open_enabled,
      form.wechat_connect_mp_enabled,
      form.wechat_connect_mobile_enabled,
      form.wechat_connect_mode,
    )
    form.wechat_connect_open_enabled = capabilities.openEnabled
    form.wechat_connect_mp_enabled = capabilities.mpEnabled
    form.wechat_connect_mobile_enabled = capabilities.mobileEnabled
    form.wechat_connect_mode = deriveWeChatConnectStoredMode(
      capabilities.openEnabled,
      capabilities.mpEnabled,
      capabilities.mobileEnabled,
      form.wechat_connect_mode,
    )
    form.wechat_connect_scopes = defaultWeChatConnectScopesForMode(form.wechat_connect_mode)
  }

  function handleWeChatOpenEnabledChange(value: boolean) {
    form.wechat_connect_open_enabled = value
    syncWeChatConnectMode(value ? 'open' : undefined)
  }

  function handleWeChatMPEnabledChange(value: boolean) {
    form.wechat_connect_mp_enabled = value
    if (value) {
      form.wechat_connect_mobile_enabled = false
    }
    syncWeChatConnectMode(value ? 'mp' : undefined)
  }

  function handleWeChatMobileEnabledChange(value: boolean) {
    form.wechat_connect_mobile_enabled = value
    if (value) {
      form.wechat_connect_mp_enabled = false
    }
    syncWeChatConnectMode(value ? 'mobile' : undefined)
  }

  async function setAndCopyWeChatRedirectUrl() {
    const url = wechatRedirectUrlSuggestion.value
    if (!url) return

    form.wechat_connect_redirect_url = url
    await copyToClipboard(url, t('admin.settings.wechatConnect.redirectUrlSetAndCopied'))
  }

  const oidcRedirectUrlSuggestion = computed(() => {
    return buildApiCallbackUrl('/auth/oauth/oidc/callback')
  })

  async function setAndCopyOIDCRedirectUrl() {
    const url = oidcRedirectUrlSuggestion.value
    if (!url) return

    form.oidc_connect_redirect_url = url
    await copyToClipboard(url, t('admin.settings.oidc.redirectUrlSetAndCopied'))
  }

  // Custom endpoint management
  function addEndpoint() {
    form.custom_endpoints.push({ name: '', endpoint: '', description: '' })
  }

  function removeEndpoint(index: number) {
    form.custom_endpoints.splice(index, 1)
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

  async function loadSettings() {
    loading.value = true
    loadFailed.value = false
    try {
      const settings = await adminSettingsStore.loadSettings()
      settings.payment_load_balance_strategy = settings.payment_load_balance_strategy || 'round-robin'
      // Only assign non-null values from backend (null means unconfigured, keep defaults)
      for (const [key, value] of Object.entries(settings)) {
        if (value !== null && value !== undefined) {
          ;(form as Record<string, unknown>)[key] = value
        }
      }
      form.affiliate_rebate_freeze_hours = 168
      form.payment_balance_recharge_multiplier = 1
      form.payment_recharge_bonus_tiers = editableRechargeBonusTiers(settings.payment_recharge_bonus_tiers)
      syncCaptchaProviderSelection()
      Object.assign(authSourceDefaults, buildAuthSourceDefaultsState(settings))
      form.default_platform_quotas = normalizePlatformQuotasMap(settings.default_platform_quotas)
      form.backend_mode_enabled = settings.backend_mode_enabled
      registrationEmailSuffixWhitelistTags.value = normalizeRegistrationEmailSuffixDomains(
        settings.registration_email_suffix_whitelist,
      )
      form.forwarded_client_ip_headers = normalizeForwardedClientIpHeaders(
        settings.forwarded_client_ip_headers,
      )
      forwardedClientIpHeaderDraft.value = ''
      tablePageSizeOptionsInput.value = formatTablePageSizeOptions(
        Array.isArray(settings.table_page_size_options)
          ? settings.table_page_size_options
          : [10, 20, 50, 100],
      )
      registrationEmailSuffixWhitelistDraft.value = ''
      form.smtp_password = ''
      smtpPasswordManuallyEdited.value = false
      form.turnstile_secret_key = ''
      form.tencent_captcha_app_secret_key = ''
      form.tencent_captcha_cloud_secret_id = ''
      form.tencent_captcha_cloud_secret_key = ''
      form.aliyun_captcha_access_key_secret = ''
      form.dingtalk_connect_client_secret = ''
      form.github_oauth_client_secret = ''
      form.google_oauth_client_secret = ''
      form.wechat_connect_app_secret = ''
      form.wechat_connect_open_app_secret = ''
      form.wechat_connect_mp_app_secret = ''
      form.wechat_connect_mobile_app_secret = ''
      const wechatCapabilities = resolveWeChatConnectModeCapabilities(
        settings.wechat_connect_open_enabled,
        settings.wechat_connect_mp_enabled,
        settings.wechat_connect_mobile_enabled,
        settings.wechat_connect_mode,
      )
      form.wechat_connect_open_enabled = wechatCapabilities.openEnabled
      form.wechat_connect_mp_enabled = wechatCapabilities.mpEnabled
      form.wechat_connect_mobile_enabled = wechatCapabilities.mobileEnabled
      form.wechat_connect_mode = deriveWeChatConnectStoredMode(
        wechatCapabilities.openEnabled,
        wechatCapabilities.mpEnabled,
        wechatCapabilities.mobileEnabled,
        settings.wechat_connect_mode,
      )
      const legacyWeChatAppID = String(settings.wechat_connect_app_id || '').trim()
      const legacyWeChatSecretConfigured = Boolean(settings.wechat_connect_app_secret_configured)
      if (!form.wechat_connect_open_app_id && wechatCapabilities.openEnabled) {
        form.wechat_connect_open_app_id = legacyWeChatAppID
      }
      if (!form.wechat_connect_mp_app_id && wechatCapabilities.mpEnabled) {
        form.wechat_connect_mp_app_id = legacyWeChatAppID
      }
      if (!form.wechat_connect_mobile_app_id && wechatCapabilities.mobileEnabled) {
        form.wechat_connect_mobile_app_id = legacyWeChatAppID
      }
      if (!form.wechat_connect_open_app_secret_configured && wechatCapabilities.openEnabled) {
        form.wechat_connect_open_app_secret_configured = legacyWeChatSecretConfigured
      }
      if (!form.wechat_connect_mp_app_secret_configured && wechatCapabilities.mpEnabled) {
        form.wechat_connect_mp_app_secret_configured = legacyWeChatSecretConfigured
      }
      if (!form.wechat_connect_mobile_app_secret_configured && wechatCapabilities.mobileEnabled) {
        form.wechat_connect_mobile_app_secret_configured = legacyWeChatSecretConfigured
      }
      form.wechat_connect_scopes = defaultWeChatConnectScopesForMode(form.wechat_connect_mode)
      form.oidc_connect_client_secret = ''
    } catch (error: unknown) {
      loadFailed.value = true
      appStore.showError(extractApiErrorMessage(error, t('admin.settings.failedToLoad')))
    } finally {
      loading.value = false
    }
  }

  async function saveSettings(section?: SettingsSection) {
    saving.value = true
    try {
      const saveAllSections = !section
      const savePlatform = saveAllSections || section === 'platform'
      const saveAccess = saveAllSections || section === 'access'
      const savePayment = saveAllSections || section === 'payment'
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

      if (saveAccess && form.wechat_connect_mp_enabled && form.wechat_connect_mobile_enabled) {
        appStore.showError(
          localText(
            '公众号和移动应用不能同时启用。',
            'Official Account and Mobile App cannot be enabled at the same time.',
          ),
        )
        return
      }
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
      if (!isValidHttpUrl(form.frontend_url)) form.frontend_url = ''
      if (!isValidHttpUrl(form.doc_url)) form.doc_url = ''
      syncWeChatConnectMode()
      const wechatStoredMode = deriveWeChatConnectStoredMode(
        form.wechat_connect_open_enabled,
        form.wechat_connect_mp_enabled,
        form.wechat_connect_mobile_enabled,
        form.wechat_connect_mode,
      )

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
        totp_enabled: form.totp_enabled,
        passkey_enabled: form.passkey_enabled,
        session_binding_enabled: form.session_binding_enabled,
        step_up_enabled: form.step_up_enabled,
        // 清空数字框时 v-model.number 会得到空串，后端 int 字段解析空串会 400 拒绝整次保存；
        // 空/非法值回退默认 180（与后端 parseAuditLogRetentionDays("") 语义一致，0 仍表示永久保留）。
        audit_log_retention_days: Number.isFinite(form.audit_log_retention_days)
          ? form.audit_log_retention_days
          : 180,
        default_balance: form.default_balance,
        bonus_balance_default_validity_days: Math.max(
          1,
          Math.min(3650, Number(form.bonus_balance_default_validity_days) || 90),
        ),
        affiliate_rebate_rate: Math.min(100, Math.max(0, Number(form.affiliate_rebate_rate) || 0)),
        affiliate_rebate_recipient: 'inviter',
        affiliate_rebate_freeze_hours: 168,
        affiliate_transfer_validity_days: Math.max(
          1,
          Math.min(3650, Math.floor(Number(form.affiliate_transfer_validity_days) || 90)),
        ),
        affiliate_rebate_duration_days: Math.max(
          0,
          Math.min(3650, Math.floor(Number(form.affiliate_rebate_duration_days) || 0)),
        ),
        affiliate_rebate_per_invitee_cap: Math.max(0, Number(form.affiliate_rebate_per_invitee_cap) || 0),
        affiliate_admin_recharge_enabled: form.affiliate_admin_recharge_enabled,
        affiliate_inviter_binding_reward_points: Math.min(
          1_000_000_000,
          Math.max(0, Number(form.affiliate_inviter_binding_reward_points) || 0),
        ),
        affiliate_inviter_binding_reward_validity_days: Math.max(
          1,
          Math.min(3650, Math.floor(Number(form.affiliate_inviter_binding_reward_validity_days) || 90)),
        ),
        affiliate_invitee_binding_reward_points: Math.min(
          1_000_000_000,
          Math.max(0, Number(form.affiliate_invitee_binding_reward_points) || 0),
        ),
        affiliate_invitee_binding_reward_validity_days: Math.max(
          1,
          Math.min(3650, Math.floor(Number(form.affiliate_invitee_binding_reward_validity_days) || 90)),
        ),
        default_concurrency: form.default_concurrency,
        force_email_on_third_party_signup: form.force_email_on_third_party_signup,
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
        dingtalk_connect_enabled: form.dingtalk_connect_enabled,
        dingtalk_connect_client_id: form.dingtalk_connect_client_id,
        dingtalk_connect_client_secret: form.dingtalk_connect_client_secret || undefined,
        dingtalk_connect_redirect_url: form.dingtalk_connect_redirect_url,
        dingtalk_connect_corp_restriction_policy: form.dingtalk_connect_corp_restriction_policy,
        dingtalk_connect_internal_corp_id: form.dingtalk_connect_internal_corp_id,
        dingtalk_connect_bypass_registration: form.dingtalk_connect_bypass_registration,
        dingtalk_connect_sync_corp_email: form.dingtalk_connect_sync_corp_email,
        dingtalk_connect_sync_display_name: form.dingtalk_connect_sync_display_name,
        dingtalk_connect_sync_dept: form.dingtalk_connect_sync_dept,
        dingtalk_connect_sync_corp_email_attr_key: form.dingtalk_connect_sync_corp_email_attr_key,
        dingtalk_connect_sync_display_name_attr_key: form.dingtalk_connect_sync_display_name_attr_key,
        dingtalk_connect_sync_dept_attr_key: form.dingtalk_connect_sync_dept_attr_key,
        dingtalk_connect_sync_corp_email_attr_name: form.dingtalk_connect_sync_corp_email_attr_name,
        dingtalk_connect_sync_display_name_attr_name: form.dingtalk_connect_sync_display_name_attr_name,
        dingtalk_connect_sync_dept_attr_name: form.dingtalk_connect_sync_dept_attr_name,
        wechat_connect_enabled: form.wechat_connect_enabled,
        wechat_connect_app_id:
          form.wechat_connect_open_app_id ||
          form.wechat_connect_mp_app_id ||
          form.wechat_connect_mobile_app_id ||
          form.wechat_connect_app_id,
        wechat_connect_app_secret: form.wechat_connect_app_secret || undefined,
        wechat_connect_open_app_id: form.wechat_connect_open_app_id,
        wechat_connect_open_app_secret: form.wechat_connect_open_app_secret || undefined,
        wechat_connect_mp_app_id: form.wechat_connect_mp_app_id,
        wechat_connect_mp_app_secret: form.wechat_connect_mp_app_secret || undefined,
        wechat_connect_mobile_app_id: form.wechat_connect_mobile_app_id,
        wechat_connect_mobile_app_secret: form.wechat_connect_mobile_app_secret || undefined,
        wechat_connect_open_enabled: form.wechat_connect_open_enabled,
        wechat_connect_mp_enabled: form.wechat_connect_mp_enabled,
        wechat_connect_mobile_enabled: form.wechat_connect_mobile_enabled,
        wechat_connect_mode: wechatStoredMode,
        wechat_connect_scopes: defaultWeChatConnectScopesForMode(wechatStoredMode),
        wechat_connect_redirect_url: form.wechat_connect_redirect_url,
        wechat_connect_frontend_redirect_url: form.wechat_connect_frontend_redirect_url,
        oidc_connect_enabled: form.oidc_connect_enabled,
        oidc_connect_provider_name: form.oidc_connect_provider_name,
        oidc_connect_client_id: form.oidc_connect_client_id,
        oidc_connect_client_secret: form.oidc_connect_client_secret || undefined,
        oidc_connect_issuer_url: form.oidc_connect_issuer_url,
        oidc_connect_discovery_url: form.oidc_connect_discovery_url,
        oidc_connect_authorize_url: form.oidc_connect_authorize_url,
        oidc_connect_token_url: form.oidc_connect_token_url,
        oidc_connect_userinfo_url: form.oidc_connect_userinfo_url,
        oidc_connect_jwks_url: form.oidc_connect_jwks_url,
        oidc_connect_scopes: form.oidc_connect_scopes,
        oidc_connect_redirect_url: form.oidc_connect_redirect_url,
        oidc_connect_frontend_redirect_url: form.oidc_connect_frontend_redirect_url,
        oidc_connect_token_auth_method: form.oidc_connect_token_auth_method,
        oidc_connect_use_pkce: form.oidc_connect_use_pkce,
        oidc_connect_validate_id_token: form.oidc_connect_validate_id_token,
        oidc_connect_allowed_signing_algs: form.oidc_connect_allowed_signing_algs,
        oidc_connect_clock_skew_seconds: form.oidc_connect_clock_skew_seconds,
        oidc_connect_require_email_verified: form.oidc_connect_require_email_verified,
        oidc_connect_userinfo_email_path: form.oidc_connect_userinfo_email_path,
        oidc_connect_userinfo_id_path: form.oidc_connect_userinfo_id_path,
        oidc_connect_userinfo_username_path: form.oidc_connect_userinfo_username_path,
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
        balance_low_notify_recharge_url: (form.balance_low_notify_recharge_url =
          form.balance_low_notify_recharge_url || currentOrigin),
        account_quota_notify_enabled: form.account_quota_notify_enabled,
        account_quota_notify_emails: (form.account_quota_notify_emails || []).filter(
          (e) => e.email.trim() !== '',
        ),
      }

      payload.default_platform_quotas = sanitizePlatformQuotasMap(form.default_platform_quotas)
      appendAuthSourceDefaultsToUpdateRequest(payload, authSourceDefaults)

      const requestPayload = section ? pickSectionPayload(payload, section) : payload
      const updated = await settingsStepUp.run(() => adminAPI.settings.updateSettings(requestPayload))
      for (const [key, value] of Object.entries(updated)) {
        if (value !== null && value !== undefined) {
          ;(form as Record<string, unknown>)[key] = value
        }
      }
      Object.assign(authSourceDefaults, buildAuthSourceDefaultsState(updated))
      form.default_platform_quotas = normalizePlatformQuotasMap(updated.default_platform_quotas)
      registrationEmailSuffixWhitelistTags.value = normalizeRegistrationEmailSuffixDomains(
        updated.registration_email_suffix_whitelist,
      )
      form.forwarded_client_ip_headers = normalizeForwardedClientIpHeaders(
        updated.forwarded_client_ip_headers,
      )
      forwardedClientIpHeaderDraft.value = ''
      tablePageSizeOptionsInput.value = formatTablePageSizeOptions(
        Array.isArray(updated.table_page_size_options) ? updated.table_page_size_options : [10, 20, 50, 100],
      )
      registrationEmailSuffixWhitelistDraft.value = ''
      form.smtp_password = ''
      smtpPasswordManuallyEdited.value = false
      form.turnstile_secret_key = ''
      form.aliyun_captcha_access_key_secret = ''
      form.dingtalk_connect_client_secret = ''
      form.github_oauth_client_secret = ''
      form.google_oauth_client_secret = ''
      form.wechat_connect_app_secret = ''
      form.wechat_connect_open_app_secret = ''
      form.wechat_connect_mp_app_secret = ''
      form.wechat_connect_mobile_app_secret = ''
      const updatedWechatCapabilities = resolveWeChatConnectModeCapabilities(
        updated.wechat_connect_open_enabled,
        updated.wechat_connect_mp_enabled,
        updated.wechat_connect_mobile_enabled,
        updated.wechat_connect_mode,
      )
      form.wechat_connect_open_enabled = updatedWechatCapabilities.openEnabled
      form.wechat_connect_mp_enabled = updatedWechatCapabilities.mpEnabled
      form.wechat_connect_mobile_enabled = updatedWechatCapabilities.mobileEnabled
      form.wechat_connect_mode = deriveWeChatConnectStoredMode(
        updatedWechatCapabilities.openEnabled,
        updatedWechatCapabilities.mpEnabled,
        updatedWechatCapabilities.mobileEnabled,
        updated.wechat_connect_mode,
      )
      form.wechat_connect_scopes = defaultWeChatConnectScopesForMode(form.wechat_connect_mode)
      form.oidc_connect_client_secret = ''
      await refreshAvailability()
      lastSavedSection.value = section ?? null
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

  async function saveSection() {
    await saveSettings(settingsSection.value)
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
      await saveSettings()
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
    void loadSettings().then(() => {
      if (settingsSection.value === 'feature-affiliate') {
        loadAffiliateUsers()
        restoreAffiliateBackfill()
      }
    })
    loadSectionData(settingsSection.value)
  })

  // =========================
  // Affiliate (邀请返利) 专属用户管理
  // =========================

  interface AffiliateState {
    loading: boolean
    entries: AffiliateAdminEntry[]
    total: number
    page: number
    pageSize: number
    search: string
    selected: string[]
    searchTimer: number | null
  }

  const affiliateState = reactive<AffiliateState>({
    loading: false,
    entries: [],
    total: 0,
    page: 1,
    pageSize: 20,
    search: '',
    selected: [],
    searchTimer: null,
  })

  const affiliateBackfill = reactive<{
    loading: boolean
    preview: AffiliateRewardBackfillPreview | null
    run: AffiliateRewardBackfillRun | null
  }>({
    loading: false,
    preview: null,
    run: null,
  })
  const affiliateBackfillActive = computed(
    () => affiliateBackfill.run?.status === 'pending' || affiliateBackfill.run?.status === 'running',
  )
  const affiliateBackfillStorageKey = 'easysub2api.affiliateRewardBackfillRun'
  let affiliateBackfillPollTimer: number | null = null

  function scheduleAffiliateBackfillPoll(): void {
    if (affiliateBackfillPollTimer != null) window.clearTimeout(affiliateBackfillPollTimer)
    if (!affiliateBackfillActive.value || !affiliateBackfill.run) return
    affiliateBackfillPollTimer = window.setTimeout(() => {
      void loadAffiliateBackfillRun(affiliateBackfill.run!.id)
    }, 1500)
  }

  async function loadAffiliateBackfillRun(id: string): Promise<void> {
    try {
      affiliateBackfill.run = await affiliatesAPI.getRewardBackfill(id)
      if (affiliateBackfillActive.value) {
        window.localStorage.setItem(affiliateBackfillStorageKey, id)
      } else {
        window.localStorage.removeItem(affiliateBackfillStorageKey)
      }
      scheduleAffiliateBackfillPoll()
    } catch (err) {
      window.localStorage.removeItem(affiliateBackfillStorageKey)
      appStore.showError(
        extractApiErrorMessage(err, t('admin.settings.features.affiliate.backfill.loadFailed')),
      )
    }
  }

  function restoreAffiliateBackfill(): void {
    const id = window.localStorage.getItem(affiliateBackfillStorageKey)
    if (id) void loadAffiliateBackfillRun(id)
  }

  async function previewAffiliateBackfill(): Promise<void> {
    affiliateBackfill.loading = true
    try {
      affiliateBackfill.preview = await affiliatesAPI.previewRewardBackfill()
    } catch (err) {
      appStore.showError(
        extractApiErrorMessage(err, t('admin.settings.features.affiliate.backfill.previewFailed')),
      )
    } finally {
      affiliateBackfill.loading = false
    }
  }

  function confirmAffiliateBackfill(): void {
    const preview = affiliateBackfill.preview
    if (!preview || preview.eligible_relations <= 0 || affiliateBackfillActive.value) return
    openAffiliateConfirm(
      t('admin.settings.features.affiliate.backfill.confirmTitle'),
      t('admin.settings.features.affiliate.backfill.confirmMessage', {
        count: preview.eligible_relations,
        points: preview.estimated_inviter_points + preview.estimated_invitee_points,
      }),
      t('admin.settings.features.affiliate.backfill.confirmButton'),
      async () => {
        affiliateBackfill.run = await affiliatesAPI.startRewardBackfill(preview.preview_token)
        affiliateBackfill.preview = null
        window.localStorage.setItem(affiliateBackfillStorageKey, affiliateBackfill.run.id)
        scheduleAffiliateBackfillPoll()
      },
    )
  }

  onBeforeUnmount(() => {
    if (affiliateBackfillPollTimer != null) window.clearTimeout(affiliateBackfillPollTimer)
  })

  // `rate` is typed as string|number because <input type="number"> makes the form adapter’s
  // v-model auto-cast the bound value to a Number on every keystroke. We keep
  // both shapes and normalize at read time.
  interface AffiliateModalState {
    open: boolean
    mode: 'add' | 'edit'
    saving: boolean
    userQuery: string
    userResults: AffiliateSimpleUser[]
    selectedUser: AffiliateSimpleUser | null
    editingEntry: AffiliateAdminEntry | null
    code: string
    rate: string | number
    searchTimer: number | null
  }

  const affiliateModal = reactive<AffiliateModalState>({
    open: false,
    mode: 'add',
    saving: false,
    userQuery: '',
    userResults: [],
    selectedUser: null,
    editingEntry: null,
    code: '',
    rate: '',
    searchTimer: null,
  })

  const affiliateBatchModal = reactive<{
    open: boolean
    saving: boolean
    rate: string | number
  }>({
    open: false,
    saving: false,
    rate: '',
  })

  // affiliateConfirmDialog drives the project-standard <ConfirmDialog>. We can't
  // `await` the user's response from the dialog component, so the confirm action
  // runs from the @confirm callback once the user clicks the dialog's confirm
  // button.
  const affiliateConfirmDialog = reactive<{
    show: boolean
    title: string
    message: string
    confirmText: string
    pending: (() => Promise<unknown>) | null
  }>({
    show: false,
    title: '',
    message: '',
    confirmText: '',
    pending: null,
  })

  function openAffiliateConfirm(
    title: string,
    message: string,
    confirmText: string,
    fn: () => Promise<unknown>,
  ) {
    affiliateConfirmDialog.title = title
    affiliateConfirmDialog.message = message
    affiliateConfirmDialog.confirmText = confirmText
    affiliateConfirmDialog.pending = fn
    affiliateConfirmDialog.show = true
  }

  async function handleAffiliateConfirm() {
    const fn = affiliateConfirmDialog.pending
    affiliateConfirmDialog.show = false
    affiliateConfirmDialog.pending = null
    if (!fn) return
    try {
      await fn()
      appStore.showSuccess(t('common.saved'))
      await loadAffiliateUsers()
    } catch (err) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    }
  }

  function cancelAffiliateConfirm() {
    affiliateConfirmDialog.show = false
    affiliateConfirmDialog.pending = null
  }

  // debounceTimer wires a single timer slot to a callback with a delay,
  // canceling any pending invocation. Used for type-as-you-go search inputs.
  function debounceTimer(slot: { searchTimer: number | null }, delayMs: number, run: () => void) {
    if (slot.searchTimer != null) window.clearTimeout(slot.searchTimer)
    slot.searchTimer = window.setTimeout(run, delayMs)
  }

  // parseRebateRate validates 0-100 numeric input. Returns the parsed number on
  // success, null when the field is empty (caller decides empty semantics), or
  // undefined on invalid input (after surfacing a toast).
  //
  // Accepts unknown because <input type="number"> makes the form binding coerce
  // the value to Number on each keystroke (e.g. typing "30" lands a `30: number`
  // in state, not a `"30": string`). String("") and (30).trim() would crash, so
  // we normalize here instead of forcing every caller to remember.
  function parseRebateRate(raw: unknown): number | null | undefined {
    const s = String(raw ?? '').trim()
    if (s === '') return null
    const parsed = Number(s)
    if (Number.isNaN(parsed) || parsed < 0 || parsed > 100) {
      appStore.showError(t('admin.settings.features.affiliate.modal.errorBadRate'))
      return undefined
    }
    return parsed
  }

  async function loadAffiliateUsers() {
    affiliateState.loading = true
    try {
      const res = await affiliatesAPI.listUsers({
        page: affiliateState.page,
        page_size: affiliateState.pageSize,
        search: affiliateState.search,
      })
      affiliateState.entries = res.items ?? []
      affiliateState.total = res.total ?? 0
      // Drop selections that are no longer visible.
      const visibleIds = new Set(affiliateState.entries.map((e) => e.user_id))
      affiliateState.selected = affiliateState.selected.filter((id) => visibleIds.has(id))
    } catch (err) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    } finally {
      affiliateState.loading = false
    }
  }

  function onAffiliateSearchInput() {
    debounceTimer(affiliateState, 300, () => {
      affiliateState.page = 1
      loadAffiliateUsers()
    })
  }

  function changeAffiliatePage(page: number) {
    if (page < 1) return
    affiliateState.page = page
    loadAffiliateUsers()
  }

  function toggleAffiliateSelectAll(e: Event) {
    const checked = (e.target as HTMLInputElement).checked
    affiliateState.selected = checked ? affiliateState.entries.map((entry) => entry.user_id) : []
  }

  function toggleAffiliateSelect(userId: string) {
    const idx = affiliateState.selected.indexOf(userId)
    if (idx >= 0) affiliateState.selected.splice(idx, 1)
    else affiliateState.selected.push(userId)
  }

  // openAffiliateModal opens the add/edit modal, prefilling fields from the
  // edited entry when present and resetting them otherwise.
  function openAffiliateModal(entry: AffiliateAdminEntry | null) {
    affiliateModal.open = true
    affiliateModal.mode = entry ? 'edit' : 'add'
    affiliateModal.userQuery = ''
    affiliateModal.userResults = []
    affiliateModal.selectedUser = null
    affiliateModal.editingEntry = entry
    affiliateModal.code = entry?.aff_code_custom ? entry.aff_code : ''
    affiliateModal.rate = entry?.aff_rebate_rate_percent != null ? String(entry.aff_rebate_rate_percent) : ''
  }

  function closeAffiliateModal() {
    affiliateModal.open = false
    if (affiliateModal.searchTimer != null) {
      window.clearTimeout(affiliateModal.searchTimer)
      affiliateModal.searchTimer = null
    }
  }

  function onAffiliateUserSearchInput() {
    const q = affiliateModal.userQuery.trim()
    if (!q) {
      affiliateModal.userResults = []
      return
    }
    debounceTimer(affiliateModal, 300, async () => {
      try {
        affiliateModal.userResults = await affiliatesAPI.lookupUsers(q)
      } catch (err) {
        appStore.showError(extractApiErrorMessage(err, t('common.error')))
      }
    })
  }

  // selectAffiliateUser picks a user from the dropdown and collapses the search
  // UI. Clearing the result list also clears the visual dropdown.
  function selectAffiliateUser(user: AffiliateSimpleUser) {
    affiliateModal.selectedUser = user
    affiliateModal.userQuery = ''
    affiliateModal.userResults = []
  }

  function clearSelectedAffiliateUser() {
    affiliateModal.selectedUser = null
  }

  // affiliateModalCanSubmit guards the Save button: must have a user picked AND
  // produce at least one field change. Without this the admin could "save" an
  // empty payload that silently does nothing — the user reported exactly that
  // confusion.
  const affiliateModalCanSubmit = computed(() => {
    if (affiliateModal.mode === 'add') {
      if (!affiliateModal.selectedUser) return false
    } else if (!affiliateModal.editingEntry) {
      return false
    }
    const codeFilled = affiliateModal.code.trim() !== ''
    const rateFilled = String(affiliateModal.rate ?? '').trim() !== ''
    if (codeFilled || rateFilled) return true
    // Edit mode + empty rate input is a meaningful "clear" only if the user
    // currently has an exclusive rate to clear.
    return affiliateModal.mode === 'edit' && affiliateModal.editingEntry?.aff_rebate_rate_percent != null
  })

  async function submitAffiliateModal() {
    if (!affiliateModalCanSubmit.value) {
      // Should be unreachable because the button is disabled, but keep a guard.
      appStore.showError(t('admin.settings.features.affiliate.modal.errorEmpty'))
      return
    }

    let userId: string
    if (affiliateModal.mode === 'add') {
      userId = affiliateModal.selectedUser!.id
    } else {
      userId = affiliateModal.editingEntry!.user_id
    }

    const payload: Parameters<typeof affiliatesAPI.updateUserSettings>[1] = {}
    const codeRaw = affiliateModal.code.trim()
    if (codeRaw) payload.aff_code = codeRaw.toUpperCase()

    const rateInput = parseRebateRate(affiliateModal.rate)
    if (rateInput === undefined) return // toast already shown
    if (rateInput === null) {
      if (affiliateModal.mode === 'edit' && affiliateModal.editingEntry?.aff_rebate_rate_percent != null) {
        payload.clear_rebate_rate = true
      }
    } else {
      payload.aff_rebate_rate_percent = rateInput
    }

    affiliateModal.saving = true
    try {
      await affiliatesAPI.updateUserSettings(userId, payload)
      appStore.showSuccess(t('common.saved'))
      closeAffiliateModal()
      affiliateState.page = 1
      await loadAffiliateUsers()
    } catch (err) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    } finally {
      affiliateModal.saving = false
    }
  }

  // askResetAffiliateUser prompts via the project ConfirmDialog, then on confirm
  // calls the backend "reset all" endpoint that clears both the exclusive rate
  // AND regenerates the invite code as a system random one.
  function askResetAffiliateUser(entry: AffiliateAdminEntry) {
    openAffiliateConfirm(
      t('admin.settings.features.affiliate.customUsers.resetTitle'),
      t('admin.settings.features.affiliate.customUsers.resetMessage', {
        email: entry.email || `#${entry.user_id}`,
      }),
      t('common.delete'),
      () => affiliatesAPI.clearUserSettings(entry.user_id),
    )
  }

  function openAffiliateBatchModal() {
    if (affiliateState.selected.length === 0) return
    affiliateBatchModal.open = true
    affiliateBatchModal.rate = ''
  }

  async function submitAffiliateBatchModal() {
    const rateInput = parseRebateRate(affiliateBatchModal.rate)
    if (rateInput === undefined) return
    const userIDs = [...affiliateState.selected]
    const payload: Parameters<typeof affiliatesAPI.batchSetRate>[0] =
      rateInput === null
        ? { user_ids: userIDs, clear: true }
        : { user_ids: userIDs, aff_rebate_rate_percent: rateInput }

    affiliateBatchModal.saving = true
    try {
      await affiliatesAPI.batchSetRate(payload)
      appStore.showSuccess(t('common.saved'))
      affiliateBatchModal.open = false
      affiliateState.selected = []
      await loadAffiliateUsers()
    } catch (err) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    } finally {
      affiliateBatchModal.saving = false
    }
  }

  // bypass_registration 与身份同步三开关仅在 internal_only 模式下生效。切换 policy 到其它值时，
  // 立即把相关字段重置为 false，避免保存请求里残留旧值。后端 admin handler 与
  // 配置加载层都有 coerce 兜底，这里是 UX 层的同步而非安全防线。
  watch(
    () => form.dingtalk_connect_corp_restriction_policy,
    (policy) => {
      if (policy !== 'internal_only') {
        if (form.dingtalk_connect_bypass_registration) form.dingtalk_connect_bypass_registration = false
        if (form.dingtalk_connect_sync_corp_email) form.dingtalk_connect_sync_corp_email = false
        if (form.dingtalk_connect_sync_display_name) form.dingtalk_connect_sync_display_name = false
        if (form.dingtalk_connect_sync_dept) form.dingtalk_connect_sync_dept = false
      }
    },
  )

  const $ = ui.bindings({
    loading,
    saveSection,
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
    isZhLocale,
    setAndCopyEmailOAuthRedirectUrl,
    githubOAuthRedirectUrlSuggestion,
    googleOAuthRedirectUrlSuggestion,
    handleWeChatOpenEnabledChange,
    handleWeChatMPEnabledChange,
    handleWeChatMobileEnabledChange,
    setAndCopyWeChatRedirectUrl,
    wechatRedirectUrlSuggestion,
    setAndCopyOIDCRedirectUrl,
    oidcRedirectUrlSuggestion,
    authSourceDefaultsMeta,
    authSourceDefaults,
    themeAccentPresets,
    tablePageSizeOptionsInput,
    removeEndpoint,
    addEndpoint,
    affiliateBackfill,
    affiliateBackfillActive,
    previewAffiliateBackfill,
    confirmAffiliateBackfill,
    openAffiliateModal,
    onAffiliateSearchInput,
    affiliateState,
    openAffiliateBatchModal,
    toggleAffiliateSelectAll,
    toggleAffiliateSelect,
    askResetAffiliateUser,
    changeAffiliatePage,
    closeAffiliateModal,
    affiliateModal,
    clearSelectedAffiliateUser,
    onAffiliateUserSearchInput,
    selectAffiliateUser,
    affiliateModalCanSubmit,
    submitAffiliateModal,
    affiliateBatchModal,
    submitAffiliateBatchModal,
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
    affiliateConfirmDialog,
    handleAffiliateConfirm,
    cancelAffiliateConfirm,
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
              {...ui.dom({
                'data-s-69ebd0059': '',
                onSubmit: ui.event(['prevent'], $.saveSection),
                className: 'settings-page-form',
                noValidate: true,
              })}
            >
              <AdminPageLayout table={false} slots={{
                filters: () => $.topics.length > 0 && (
                  <nav
                    {...ui.dom({
                      'data-s-69ebd0059': '',
                      className: 'settings-directory__topics admin-row',
                      'aria-label': $.t('admin.settings.sections.' + $.settingsSection),
                    })}
                  >
                    {ui.list($.topics, (topic) => (
                      <LiquidButton
                        key={topic}
                        {...ui.props({
                          'data-s-69ebd0059': '',
                          variant: 'ghost',
                          type: 'button',
                          'aria-pressed': $.activeTopic === topic,
                          onClick: () => {
                            $.activeTopic = topic
                          },
                        })}
                      >
                        {ui.text($.t('admin.settings.topics.' + topic))}
                      </LiquidButton>
                    ))}
                  </nav>
                ),
                actions: () => $.hasSectionSave && $.activeTopic !== 'backup' && (
                  <>
                    {$.saving || $.lastSavedSection === $.settingsSection ? (
                      <p data-s-69ebd0059="" className="settings-save-status" role="status">
                        {ui.text($.t($.saving ? 'common.saving' : 'common.saved'))}
                      </p>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-69ebd0059': '',
                          'aria-busy': $.saving,
                          type: 'submit',
                          disabled: $.saving || $.loadFailed,
                          className: 'settings-save-bar__button',
                        })}
                      >
                        {
                          <LoadingButtonContent
                            {...ui.props({
                              'data-s-69ebd0059': '',
                              loading: $.saving,
                              loadingText: $.t('admin.settings.saving'),
                            })}
                          >
                            {ui.text($.t('admin.settings.saveSettings'))}
                          </LoadingButtonContent>
                        }
                      </LiquidButton>
                    }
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
                                      {ui.text($.t('admin.settings.registration.totp'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.registration.totpHint'))}
                                    </p>
                                  }
                                  {!$.form.totp_encryption_key_configured ? (
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-12"
                                    >
                                      {ui.text($.t('admin.settings.registration.totpKeyNotConfigured'))}
                                    </p>
                                  ) : null}
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    disabled: !$.form.totp_encryption_key_configured,
                                    modelValue: $.form.totp_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.totp_enabled = $next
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
                              data-testid="passkey-settings"
                            >
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-36">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-2"
                                        >
                                          {ui.text($.t('admin.settings.security.passkey'))}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.security.passkeyHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        'data-testid': 'passkey-toggle',
                                        disabled: !$.form.passkey_configured,
                                        modelValue: $.form.passkey_enabled,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.passkey_enabled = $next
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div
                                  {...ui.dom({
                                    'data-s-69ebd0059': '',
                                    className: [
                                      'views-admin-settings-view__panel-37',
                                      $.form.passkey_configured
                                        ? 'views-admin-settings-view__panel-152'
                                        : 'views-admin-settings-view__panel-153',
                                    ],
                                    'data-testid': 'passkey-config-status',
                                  })}
                                >
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-13"
                                    >
                                      {ui.text(
                                        $.form.passkey_configured
                                          ? $.t('admin.settings.security.passkeyConfigured')
                                          : $.t('admin.settings.security.passkeyNotConfigured'),
                                      )}
                                    </p>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-14"
                                    >
                                      {ui.text($.t('admin.settings.security.passkeyRPID'))}
                                      {': '}
                                      {ui.text(
                                        $.form.passkey_rp_id ||
                                          $.t('admin.settings.security.passkeyValueNotConfigured'),
                                      )}
                                    </p>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-14"
                                    >
                                      {ui.text($.t('admin.settings.security.passkeyOrigins'))}
                                      {': '}
                                      {ui.text(
                                        $.form.passkey_rp_origins.length > 0
                                          ? $.form.passkey_rp_origins.join(', ')
                                          : $.t('admin.settings.security.passkeyValueNotConfigured'),
                                      )}
                                    </p>
                                  }
                                  {!$.form.passkey_configured ? (
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__panel-26">
                                      {ui.text($.t('admin.settings.security.passkeyDeploymentHint'))}
                                    </p>
                                  ) : null}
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
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-8">
                              {<div data-s-69ebd0059="" className="views-admin-settings-view__panel-9" />}{' '}
                              {ui.text($.t('common.loading'))}
                            </div>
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
                  {
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        hidden: !($.activeTopic === 'login'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.localText('邮箱快捷登录', 'Email OAuth Sign-in'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text(
                                $.localText(
                                  '开启 GitHub 或 Google 邮箱授权登录后，系统会读取已验证邮箱，存在则直接登录，不存在则自动注册。',
                                  'After GitHub or Google email OAuth is enabled, the system reads a verified email, signs in matching users, and auto-registers missing users.',
                                ),
                              )}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-52 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-53">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-54">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-36">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {' GitHub '}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description"
                                            >
                                              {ui.text(
                                                $.localText(
                                                  'GitHub OAuth App 需要 read:user user:email 权限，回调地址填写下方后端地址。',
                                                  'GitHub OAuth App needs read:user user:email scopes. Use the backend callback URL below.',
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
                                            modelValue: $.form.github_oauth_enabled,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.github_oauth_enabled = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {$.form.github_oauth_enabled ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-55">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-56"
                                        >
                                          {$.isZhLocale ? (
                                            <>
                                              {' 开通引导：GitHub Settings → Developer settings → '}
                                              {
                                                <a
                                                  {...ui.dom({
                                                    'data-s-69ebd0059': '',
                                                    'data-testid': 'github-oauth-apps-guide-link',
                                                    href: 'https://github.com/settings/developers',
                                                    target: '_blank',
                                                    rel: 'noopener noreferrer',
                                                    className: 'views-admin-settings-view__link-2',
                                                  })}
                                                >
                                                  {'OAuth Apps'}
                                                </a>
                                              }
                                              {
                                                ' → New OAuth App；Homepage URL 填站点域名，Authorization callback URL 填下面的后端回调地址。 '
                                              }
                                            </>
                                          ) : (
                                            <>
                                              {' Setup guide: GitHub Settings → Developer settings → '}
                                              {
                                                <a
                                                  {...ui.dom({
                                                    'data-s-69ebd0059': '',
                                                    'data-testid': 'github-oauth-apps-guide-link',
                                                    href: 'https://github.com/settings/developers',
                                                    target: '_blank',
                                                    rel: 'noopener noreferrer',
                                                    className: 'views-admin-settings-view__link-2',
                                                  })}
                                                >
                                                  {'OAuth Apps'}
                                                </a>
                                              }
                                              {
                                                ' → New OAuth App. Use your site origin as Homepage URL and the backend callback URL below as Authorization callback URL. '
                                              }
                                            </>
                                          )}
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-57"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {'Client ID'}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: 'GitHub OAuth Client ID',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.github_oauth_client_id,
                                                      ($next: any) => {
                                                        $.form.github_oauth_client_id = $next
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
                                                  {'Client Secret'}
                                                </label>
                                              }
                                              {
                                                <LiquidInput passwordToggle={false}
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'password',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.form
                                                        .github_oauth_client_secret_configured
                                                        ? $.localText(
                                                            '密钥已配置，留空以保留当前值。',
                                                            'Secret configured. Leave empty to keep the current value.',
                                                          )
                                                        : 'GitHub OAuth Client Secret',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'password',
                                                      $.form.github_oauth_client_secret,
                                                      ($next: any) => {
                                                        $.form.github_oauth_client_secret = $next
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
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.localText('后端回调地址', 'Backend Callback URL'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'url',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder:
                                                    'https://your-domain.com/api/v1/auth/oauth/github/callback',
                                                },
                                                ui.control(
                                                  'input',
                                                  'url',
                                                  $.form.github_oauth_redirect_url,
                                                  ($next: any) => {
                                                    $.form.github_oauth_redirect_url = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-51"
                                            >
                                              {
                                                <LiquidButton
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    variant: 'outline',
                                                    size: 'sm',
                                                    type: 'button',
                                                    className:
                                                      'views-admin-settings-view__action-14',
                                                    onClick: () => {
                                                      $.setAndCopyEmailOAuthRedirectUrl('github')
                                                    },
                                                  })}
                                                >
                                                  {ui.text($.localText('生成并复制', 'Generate and copy'))}
                                                </LiquidButton>
                                              }
                                              {$.githubOAuthRedirectUrlSuggestion ? (
                                                <code
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__code-3"
                                                >
                                                  {ui.text($.githubOAuthRedirectUrlSuggestion)}
                                                </code>
                                              ) : null}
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
                                              {ui.text($.localText('前端回跳地址', 'Frontend Callback URL'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: '/auth/oauth/callback',
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.form.github_oauth_frontend_redirect_url,
                                                  ($next: any) => {
                                                    $.form.github_oauth_frontend_redirect_url = $next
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
                                  ) : null}
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-54">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-36">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {' Google '}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description"
                                            >
                                              {ui.text(
                                                $.localText(
                                                  'Google OAuth 客户端需要 openid email profile 范围，并在凭据里登记后端回调地址。',
                                                  'Google OAuth client needs openid email profile scopes and the backend callback URL registered in credentials.',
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
                                            modelValue: $.form.google_oauth_enabled,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.google_oauth_enabled = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {$.form.google_oauth_enabled ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-55">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-56"
                                        >
                                          {ui.text(
                                            $.localText(
                                              '开通引导：Google Cloud Console → APIs & Services → OAuth consent screen 完成同意屏幕；Credentials → Create Credentials → OAuth client ID，类型选择 Web application，并把下面地址加入 Authorized redirect URIs。',
                                              'Setup guide: Google Cloud Console → APIs & Services → OAuth consent screen, then Credentials → Create Credentials → OAuth client ID, choose Web application, and add the URL below to Authorized redirect URIs.',
                                            ),
                                          )}
                                        </div>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-57"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {'Client ID'}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: 'Google OAuth Client ID',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.google_oauth_client_id,
                                                      ($next: any) => {
                                                        $.form.google_oauth_client_id = $next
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
                                                  {'Client Secret'}
                                                </label>
                                              }
                                              {
                                                <LiquidInput passwordToggle={false}
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'password',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.form
                                                        .google_oauth_client_secret_configured
                                                        ? $.localText(
                                                            '密钥已配置，留空以保留当前值。',
                                                            'Secret configured. Leave empty to keep the current value.',
                                                          )
                                                        : 'Google OAuth Client Secret',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'password',
                                                      $.form.google_oauth_client_secret,
                                                      ($next: any) => {
                                                        $.form.google_oauth_client_secret = $next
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
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.localText('后端回调地址', 'Backend Callback URL'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'url',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder:
                                                    'https://your-domain.com/api/v1/auth/oauth/google/callback',
                                                },
                                                ui.control(
                                                  'input',
                                                  'url',
                                                  $.form.google_oauth_redirect_url,
                                                  ($next: any) => {
                                                    $.form.google_oauth_redirect_url = $next
                                                  },
                                                  [],
                                                  undefined,
                                                ),
                                              )}
                                            />
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-51"
                                            >
                                              {
                                                <LiquidButton
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    variant: 'outline',
                                                    size: 'sm',
                                                    type: 'button',
                                                    className:
                                                      'views-admin-settings-view__action-14',
                                                    onClick: () => {
                                                      $.setAndCopyEmailOAuthRedirectUrl('google')
                                                    },
                                                  })}
                                                >
                                                  {ui.text($.localText('生成并复制', 'Generate and copy'))}
                                                </LiquidButton>
                                              }
                                              {$.googleOAuthRedirectUrlSuggestion ? (
                                                <code
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__code-3"
                                                >
                                                  {ui.text($.googleOAuthRedirectUrlSuggestion)}
                                                </code>
                                              ) : null}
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
                                              {ui.text($.localText('前端回跳地址', 'Frontend Callback URL'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: '/auth/oauth/callback',
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.form.google_oauth_frontend_redirect_url,
                                                  ($next: any) => {
                                                    $.form.google_oauth_frontend_redirect_url = $next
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
                                  ) : null}
                                </div>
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
                        hidden: !($.activeTopic === 'login'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.wechatConnect.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.wechatConnect.description'))}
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
                                      {ui.text($.t('admin.settings.wechatConnect.enabledLabel'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.wechatConnect.enabledHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    'data-testid': 'wechat-connect-enabled',
                                    modelValue: $.form.wechat_connect_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.wechat_connect_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.wechat_connect_enabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-58">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-11">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-54">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-36"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <h3
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.localText('PC 应用', 'PC App'))}
                                                </h3>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description"
                                                >
                                                  {ui.text(
                                                    $.localText(
                                                      '桌面浏览器通过微信开放平台扫码登录。可与公众号或移动应用同时存在。',
                                                      'Desktop browsers sign in through WeChat Open Platform QR login. This can coexist with Official Account or Mobile App.',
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
                                                modelValue: $.form.wechat_connect_open_enabled,
                                                'data-testid': 'wechat-connect-open-enabled',
                                                onUpdateModelValue: $.handleWeChatOpenEnabledChange,
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.wechat_connect_open_enabled ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-59"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {ui.text($.localText('PC AppID', 'PC App ID'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-open-app-id',
                                                      type: 'text',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.localText(
                                                        '微信开放平台 PC 应用 AppID',
                                                        'WeChat Open Platform PC App ID',
                                                      ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.wechat_connect_open_app_id,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_open_app_id = $next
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
                                                  {ui.text($.localText('PC AppSecret', 'PC App Secret'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput passwordToggle={false}
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-open-app-secret',
                                                      type: 'password',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.form
                                                        .wechat_connect_open_app_secret_configured
                                                        ? $.localText(
                                                            '密钥已配置，留空以保留当前值。',
                                                            'Secret configured. Leave empty to keep the current value.',
                                                          )
                                                        : $.localText(
                                                            '微信开放平台 PC 应用 AppSecret',
                                                            'WeChat Open Platform PC App Secret',
                                                          ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'password',
                                                      $.form.wechat_connect_open_app_secret,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_open_app_secret = $next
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
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-54">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-36"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <h3
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.localText('公众号', 'Official Account'))}
                                                </h3>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description"
                                                >
                                                  {ui.text(
                                                    $.localText(
                                                      '仅在微信内浏览器可用；非微信环境下会显示不可用。',
                                                      'Only available inside the WeChat browser. It is shown as unavailable outside WeChat.',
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
                                                modelValue: $.form.wechat_connect_mp_enabled,
                                                'data-testid': 'wechat-connect-mp-enabled',
                                                onUpdateModelValue: $.handleWeChatMPEnabledChange,
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.wechat_connect_mp_enabled ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-59"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {ui.text(
                                                    $.localText('公众号 AppID', 'Official Account App ID'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-mp-app-id',
                                                      type: 'text',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.localText(
                                                        '公众号 AppID',
                                                        'Official Account App ID',
                                                      ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.wechat_connect_mp_app_id,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_mp_app_id = $next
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
                                                  {ui.text(
                                                    $.localText(
                                                      '公众号 AppSecret',
                                                      'Official Account App Secret',
                                                    ),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput passwordToggle={false}
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-mp-app-secret',
                                                      type: 'password',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.form
                                                        .wechat_connect_mp_app_secret_configured
                                                        ? $.localText(
                                                            '密钥已配置，留空以保留当前值。',
                                                            'Secret configured. Leave empty to keep the current value.',
                                                          )
                                                        : $.localText(
                                                            '公众号 AppSecret',
                                                            'Official Account App Secret',
                                                          ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'password',
                                                      $.form.wechat_connect_mp_app_secret,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_mp_app_secret = $next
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
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-54">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-36"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <h3
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.localText('移动应用', 'Mobile App'))}
                                                </h3>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description"
                                                >
                                                  {ui.text(
                                                    $.localText(
                                                      '原生移动端通过微信 SDK 唤起授权，网页端不会直接发起该流程。',
                                                      'Native mobile clients start authorization through the WeChat SDK. The web UI does not launch this flow directly.',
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
                                                modelValue: $.form.wechat_connect_mobile_enabled,
                                                'data-testid': 'wechat-connect-mobile-enabled',
                                                onUpdateModelValue: $.handleWeChatMobileEnabledChange,
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.wechat_connect_mobile_enabled ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-59"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-3"
                                                >
                                                  {ui.text($.localText('移动应用 AppID', 'Mobile App ID'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-mobile-app-id',
                                                      type: 'text',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.localText(
                                                        '移动应用 AppID',
                                                        'Mobile App ID',
                                                      ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.wechat_connect_mobile_app_id,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_mobile_app_id = $next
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
                                                  {ui.text(
                                                    $.localText('移动应用 AppSecret', 'Mobile App Secret'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput passwordToggle={false}
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      'data-testid': 'wechat-connect-mobile-app-secret',
                                                      type: 'password',
                                                      className: 'views-admin-settings-view__field-6 input',
                                                      placeholder: $.form
                                                        .wechat_connect_mobile_app_secret_configured
                                                        ? $.localText(
                                                            '密钥已配置，留空以保留当前值。',
                                                            'Secret configured. Leave empty to keep the current value.',
                                                          )
                                                        : $.localText(
                                                            '移动应用 AppSecret',
                                                            'Mobile App Secret',
                                                          ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'password',
                                                      $.form.wechat_connect_mobile_app_secret,
                                                      ($next: any) => {
                                                        $.form.wechat_connect_mobile_app_secret = $next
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
                                      ) : null}
                                    </div>
                                  }
                                </div>
                              }
                              {$.form.wechat_connect_open_enabled &&
                              ($.form.wechat_connect_mp_enabled || $.form.wechat_connect_mobile_enabled) ? (
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-60">
                                  {ui.text(
                                    $.localText(
                                      '如果同时启用 PC 应用和公众号/移动应用，这些应用需要挂在同一个微信开放平台主体下，否则 UnionID 无法稳定归并账号。',
                                      'When PC App is enabled together with Official Account or Mobile App, they should belong to the same WeChat Open Platform account so UnionID can merge identities reliably.',
                                    ),
                                  )}
                                </div>
                              ) : null}
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-61">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.localText('浏览器回调地址', 'Browser Redirect URL'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              'data-testid': 'wechat-connect-redirect-url',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.wechatConnect.redirectUrlPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.wechat_connect_redirect_url,
                                              ($next: any) => {
                                                $.form.wechat_connect_redirect_url = $next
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
                                            $.localText(
                                              '用于 PC 应用和公众号的网页回调。移动应用走原生 SDK 时不直接使用这个浏览器回调。',
                                              'Used by PC App and Official Account browser callbacks. Native mobile SDK flows do not start from this browser callback directly.',
                                            ),
                                          )}
                                        </p>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-51"
                                        >
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'outline',
                                                size: 'sm',
                                                type: 'button',
                                                className:
                                                  'views-admin-settings-view__action-14',
                                                onClick: $.setAndCopyWeChatRedirectUrl,
                                              })}
                                            >
                                              {ui.text($.t('admin.settings.wechatConnect.generateAndCopy'))}
                                            </LiquidButton>
                                          }
                                          {$.wechatRedirectUrlSuggestion ? (
                                            <code
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__code-3"
                                            >
                                              {ui.text($.wechatRedirectUrlSuggestion)}
                                            </code>
                                          ) : null}
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.wechatConnect.frontendRedirectUrlLabel'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          'data-testid': 'wechat-connect-frontend-redirect-url',
                                          type: 'text',
                                          className: 'views-admin-settings-view__field-6 input',
                                          placeholder: $.t(
                                            'admin.settings.wechatConnect.frontendRedirectUrlPlaceholder',
                                          ),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.wechat_connect_frontend_redirect_url,
                                          ($next: any) => {
                                            $.form.wechat_connect_frontend_redirect_url = $next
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
                                      {ui.text($.t('admin.settings.wechatConnect.frontendRedirectUrlHint'))}
                                    </p>
                                  }
                                </div>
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
                        hidden: !($.activeTopic === 'login'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.dingtalk.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.dingtalk.description'))}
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
                                      {ui.text($.t('admin.settings.dingtalk.enable'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.dingtalk.enableHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.dingtalk_connect_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.dingtalk_connect_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.dingtalk_connect_enabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-44">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.dingtalk.clientId'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.dingtalk.clientIdPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.dingtalk_connect_client_id,
                                              ($next: any) => {
                                                $.form.dingtalk_connect_client_id = $next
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
                                          {ui.text($.t('admin.settings.dingtalk.clientIdHint'))}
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
                                          {ui.text($.t('admin.settings.dingtalk.clientSecret'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput passwordToggle={false}
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'password',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.form.dingtalk_connect_client_secret_configured
                                                ? $.t(
                                                    'admin.settings.dingtalk.clientSecretConfiguredPlaceholder',
                                                  )
                                                : $.t('admin.settings.dingtalk.clientSecretPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'password',
                                              $.form.dingtalk_connect_client_secret,
                                              ($next: any) => {
                                                $.form.dingtalk_connect_client_secret = $next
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
                                            $.form.dingtalk_connect_client_secret_configured
                                              ? $.t('admin.settings.dingtalk.clientSecretConfiguredHint')
                                              : $.t('admin.settings.dingtalk.clientSecretHint'),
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
                                          {ui.text($.t('admin.settings.dingtalk.redirectUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.dingtalk.redirectUrlPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.dingtalk_connect_redirect_url,
                                              ($next: any) => {
                                                $.form.dingtalk_connect_redirect_url = $next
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
                                          {ui.text($.t('admin.settings.dingtalk.redirectUrlHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.dingtalk.corpPolicy.label'))}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-18"
                                        >
                                          {ui.text($.t('admin.settings.dingtalk.corpPolicy.hint'))}
                                        </p>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-62"
                                        >
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-6"
                                            >
                                              {
                                                <LiquidRadioField
                                                  {...ui.props(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'radio',
                                                      value: 'none',
                                                      className: 'views-admin-settings-view__field-7',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'radio',
                                                      $.form.dingtalk_connect_corp_restriction_policy,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_corp_restriction_policy =
                                                          $next
                                                      },
                                                      [],
                                                      'none',
                                                    ),
                                                  )}
                                                />
                                              }
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__text-9"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.corpPolicy.none'))}
                                                </span>
                                              }
                                            </label>
                                          }
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-6"
                                            >
                                              {
                                                <LiquidRadioField
                                                  {...ui.props(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'radio',
                                                      value: 'internal_only',
                                                      className: 'views-admin-settings-view__field-7',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'radio',
                                                      $.form.dingtalk_connect_corp_restriction_policy,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_corp_restriction_policy =
                                                          $next
                                                      },
                                                      [],
                                                      'internal_only',
                                                    ),
                                                  )}
                                                />
                                              }
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__text-9"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.corpPolicy.internalOnly'),
                                                  )}
                                                </span>
                                              }
                                            </label>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {$.form.dingtalk_connect_corp_restriction_policy === 'internal_only' ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-63">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.t('admin.settings.dingtalk.bypassRegistration'))}
                                            </label>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-5"
                                            >
                                              {ui.text($.t('admin.settings.dingtalk.bypassRegistrationHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            modelValue: $.form.dingtalk_connect_bypass_registration,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.dingtalk_connect_bypass_registration = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  ) : null}
                                  {$.form.dingtalk_connect_corp_restriction_policy === 'internal_only' ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-64">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-10"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncDisplayName'))}
                                                </label>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncDisplayNameHint'),
                                                  )}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <Toggle
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                modelValue: $.form.dingtalk_connect_sync_display_name,
                                                onUpdateModelValue: ($next: any) => {
                                                  $.form.dingtalk_connect_sync_display_name = $next
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.dingtalk_connect_sync_display_name ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-62"
                                        >
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncDisplayNameTarget'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: 'dingtalk_name',
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_display_name_attr_key,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_display_name_attr_key =
                                                          $next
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
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncAttrDisplayName'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: $.localText('钉钉姓名', 'DingTalk Name'),
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_display_name_attr_name,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_display_name_attr_name =
                                                          $next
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
                                      ) : null}
                                      {$.form.dingtalk_connect_sync_display_name ? (
                                        <p data-s-69ebd0059="" className="views-admin-settings-view__text-4">
                                          {ui.text($.t('admin.settings.dingtalk.syncDisplayNameTargetHint'))}
                                        </p>
                                      ) : null}
                                    </div>
                                  ) : null}
                                  {$.form.dingtalk_connect_corp_restriction_policy === 'internal_only' ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-64">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-10"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncCorpEmail'))}
                                                </label>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncCorpEmailHint'))}
                                                </p>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-19"
                                                >
                                                  {ui.text(
                                                    $.t(
                                                      'admin.settings.dingtalk.syncCorpEmailPermissionHint',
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
                                                modelValue: $.form.dingtalk_connect_sync_corp_email,
                                                onUpdateModelValue: ($next: any) => {
                                                  $.form.dingtalk_connect_sync_corp_email = $next
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.dingtalk_connect_sync_corp_email ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-62"
                                        >
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncCorpEmailTarget'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: 'dingtalk_email',
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_corp_email_attr_key,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_corp_email_attr_key =
                                                          $next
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
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncAttrDisplayName'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: $.localText(
                                                        '钉钉企业邮箱',
                                                        'DingTalk Corporate Email',
                                                      ),
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_corp_email_attr_name,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_corp_email_attr_name =
                                                          $next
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
                                      ) : null}
                                      {$.form.dingtalk_connect_sync_corp_email ? (
                                        <p data-s-69ebd0059="" className="views-admin-settings-view__text-4">
                                          {ui.text($.t('admin.settings.dingtalk.syncCorpEmailTargetHint'))}
                                        </p>
                                      ) : null}
                                    </div>
                                  ) : null}
                                  {$.form.dingtalk_connect_corp_restriction_policy === 'internal_only' ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-64">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-10"
                                        >
                                          {
                                            <div data-s-69ebd0059="">
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-2"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncDept'))}
                                                </label>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-5"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncDeptHint'))}
                                                </p>
                                              }
                                              {
                                                <p
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__description-19"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncDeptPermissionHint'),
                                                  )}
                                                </p>
                                              }
                                            </div>
                                          }
                                          {
                                            <Toggle
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                modelValue: $.form.dingtalk_connect_sync_dept,
                                                onUpdateModelValue: ($next: any) => {
                                                  $.form.dingtalk_connect_sync_dept = $next
                                                },
                                              })}
                                            />
                                          }
                                        </div>
                                      }
                                      {$.form.dingtalk_connect_sync_dept ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-62"
                                        >
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text($.t('admin.settings.dingtalk.syncDeptTarget'))}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: 'dingtalk_department',
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_dept_attr_key,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_dept_attr_key = $next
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
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-14"
                                            >
                                              {
                                                <label
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-7"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.dingtalk.syncAttrDisplayName'),
                                                  )}
                                                </label>
                                              }
                                              {
                                                <LiquidInput
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'text',
                                                      placeholder: $.localText(
                                                        '钉钉部门',
                                                        'DingTalk Department',
                                                      ),
                                                      className: 'views-admin-settings-view__field-8 input',
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'text',
                                                      $.form.dingtalk_connect_sync_dept_attr_name,
                                                      ($next: any) => {
                                                        $.form.dingtalk_connect_sync_dept_attr_name = $next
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
                                      ) : null}
                                      {$.form.dingtalk_connect_sync_dept ? (
                                        <p data-s-69ebd0059="" className="views-admin-settings-view__text-4">
                                          {ui.text($.t('admin.settings.dingtalk.syncDeptTargetHint'))}
                                        </p>
                                      ) : null}
                                    </div>
                                  ) : null}
                                </div>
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
                        hidden: !($.activeTopic === 'login'),
                        className: 'card',
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.oidc.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.oidc.description'))}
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
                                      {ui.text($.t('admin.settings.oidc.enable'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.oidc.enableHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.oidc_connect_enabled,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.oidc_connect_enabled = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
                          {$.form.oidc_connect_enabled ? (
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-58">
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-65">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.providerName'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.settings.oidc.providerNamePlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_provider_name,
                                              ($next: any) => {
                                                $.form.oidc_connect_provider_name = $next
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
                                          {ui.text($.t('admin.settings.oidc.clientId'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.clientIdPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_client_id,
                                              ($next: any) => {
                                                $.form.oidc_connect_client_id = $next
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
                                          {ui.text($.t('admin.settings.oidc.clientSecret'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput passwordToggle={false}
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'password',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.form.oidc_connect_client_secret_configured
                                                ? $.t('admin.settings.oidc.clientSecretConfiguredPlaceholder')
                                                : $.t('admin.settings.oidc.clientSecretPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'password',
                                              $.form.oidc_connect_client_secret,
                                              ($next: any) => {
                                                $.form.oidc_connect_client_secret = $next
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
                                            $.form.oidc_connect_client_secret_configured
                                              ? $.t('admin.settings.oidc.clientSecretConfiguredHint')
                                              : $.t('admin.settings.oidc.clientSecretHint'),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-61">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.issuerUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.issuerUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_issuer_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_issuer_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.discoveryUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.discoveryUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_discovery_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_discovery_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.authorizeUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.authorizeUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_authorize_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_authorize_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.tokenUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.tokenUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_token_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_token_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.userinfoUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.userinfoUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_userinfo_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_userinfo_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.jwksUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.jwksUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_jwks_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_jwks_url = $next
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
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-61">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.scopes'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.scopesPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_scopes,
                                              ($next: any) => {
                                                $.form.oidc_connect_scopes = $next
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
                                          {ui.text($.t('admin.settings.oidc.scopesHint'))}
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
                                          {ui.text($.t('admin.settings.oidc.redirectUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'url',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t('admin.settings.oidc.redirectUrlPlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'url',
                                              $.form.oidc_connect_redirect_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_redirect_url = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-51"
                                        >
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'outline',
                                                size: 'sm',
                                                type: 'button',
                                                className:
                                                  'views-admin-settings-view__action-14',
                                                onClick: $.setAndCopyOIDCRedirectUrl,
                                              })}
                                            >
                                              {ui.text($.t('admin.settings.oidc.quickSetCopy'))}
                                            </LiquidButton>
                                          }
                                          {$.oidcRedirectUrlSuggestion ? (
                                            <code
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__code-3"
                                            >
                                              {ui.text($.oidcRedirectUrlSuggestion)}
                                            </code>
                                          ) : null}
                                        </div>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.oidc.redirectUrlHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-66">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.frontendRedirectUrl'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.oidc.frontendRedirectUrlPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_frontend_redirect_url,
                                              ($next: any) => {
                                                $.form.oidc_connect_frontend_redirect_url = $next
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
                                          {ui.text($.t('admin.settings.oidc.frontendRedirectUrlHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-65">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.tokenAuthMethod'))}
                                        </label>
                                      }
                                      {
                                        <Select
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            className: 'views-admin-settings-view__field-6',
                                            options: [
                                              {
                                                value: 'client_secret_post',
                                                label: 'client_secret_post',
                                              },
                                              {
                                                value: 'client_secret_basic',
                                                label: 'client_secret_basic',
                                              },
                                              {
                                                value: 'none',
                                                label: 'none',
                                              },
                                            ],
                                            modelValue: $.form.oidc_connect_token_auth_method,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.oidc_connect_token_auth_method = $next
                                            },
                                          })}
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
                                          {ui.text($.t('admin.settings.oidc.clockSkewSeconds'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'number',
                                              min: '0',
                                              max: '600',
                                              className: 'input',
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.form.oidc_connect_clock_skew_seconds,
                                              ($next: any) => {
                                                $.form.oidc_connect_clock_skew_seconds = $next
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
                                          {ui.text($.t('admin.settings.oidc.allowedSigningAlgs'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.oidc.allowedSigningAlgsPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_allowed_signing_algs,
                                              ($next: any) => {
                                                $.form.oidc_connect_allowed_signing_algs = $next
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
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-65">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-67">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.t('admin.settings.oidc.usePkce'))}
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            'data-testid': 'oidc-connect-use-pkce',
                                            modelValue: $.form.oidc_connect_use_pkce,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.oidc_connect_use_pkce = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-67">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.t('admin.settings.oidc.validateIdToken'))}
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            'data-testid': 'oidc-connect-validate-id-token',
                                            modelValue: $.form.oidc_connect_validate_id_token,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.oidc_connect_validate_id_token = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-67">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.t('admin.settings.oidc.requireEmailVerified'))}
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <Toggle
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            modelValue: $.form.oidc_connect_require_email_verified,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.oidc_connect_require_email_verified = $next
                                            },
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-65">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.oidc.userinfoEmailPath'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.oidc.userinfoEmailPathPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_userinfo_email_path,
                                              ($next: any) => {
                                                $.form.oidc_connect_userinfo_email_path = $next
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
                                          {ui.text($.t('admin.settings.oidc.userinfoIdPath'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.oidc.userinfoIdPathPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_userinfo_id_path,
                                              ($next: any) => {
                                                $.form.oidc_connect_userinfo_id_path = $next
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
                                          {ui.text($.t('admin.settings.oidc.userinfoUsernamePath'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-6 input',
                                              placeholder: $.t(
                                                'admin.settings.oidc.userinfoUsernamePathPlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.oidc_connect_userinfo_username_path,
                                              ($next: any) => {
                                                $.form.oidc_connect_userinfo_username_path = $next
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
                          ) : null}
                        </div>
                      }
                    </div>
                  }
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
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-67">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-2">
                                      {ui.text($.t('admin.settings.authSourceDefaults.requireEmailLabel'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-5"
                                    >
                                      {ui.text($.t('admin.settings.authSourceDefaults.requireEmailHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <Toggle
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    modelValue: $.form.force_email_on_third_party_signup,
                                    onUpdateModelValue: ($next: any) => {
                                      $.form.force_email_on_third_party_signup = $next
                                    },
                                  })}
                                />
                              }
                            </div>
                          }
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
                <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                  {
                    <div data-s-69ebd0059="" className="settings-platform-cards">
                      {
                        <div
                          {...ui.dom({
                            'data-s-69ebd0059': '',
                            hidden: !($.activeTopic === 'site'),
                            className: 'card settings-platform-card',
                          })}
                        >
                          {
                            <div data-s-69ebd0059="" className="settings-platform-card__header">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                      {ui.text($.t('admin.settings.site.sections.runtime.title'))}
                                    </h2>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.site.sections.runtime.description'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-69ebd0059=""
                              className="views-admin-settings-view__panel-52 card-body"
                            >
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-115">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <h3 data-s-69ebd0059="" className="views-admin-settings-view__text-2">
                                          {ui.text($.t('admin.settings.site.backendMode'))}
                                        </h3>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-16"
                                        >
                                          {ui.text($.t('admin.settings.site.backendModeDescription'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        modelValue: $.form.backend_mode_enabled,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.backend_mode_enabled = $next
                                        },
                                      })}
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
                            hidden: !($.activeTopic === 'site'),
                            className: 'card settings-platform-card',
                          })}
                        >
                          {
                            <div data-s-69ebd0059="" className="settings-platform-card__header">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                      {ui.text($.t('admin.settings.site.sections.branding.title'))}
                                    </h2>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.site.sections.branding.description'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-69ebd0059=""
                              className="views-admin-settings-view__panel-52 card-body"
                            >
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-47">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-3"
                                        >
                                          {ui.text($.t('admin.settings.site.siteName'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.settings.site.siteNamePlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.site_name,
                                              ($next: any) => {
                                                $.form.site_name = $next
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
                                          {ui.text($.t('admin.settings.site.siteNameHint'))}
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
                                          {ui.text($.t('admin.settings.site.themeAccent'))}
                                        </label>
                                      }
                                      {
                                        <div data-s-69ebd0059="" className="theme-swatch-row">
                                          {ui.list($.themeAccentPresets, (preset) => (
                                            <button
                                              key={preset.id}
                                              {...ui.dom({
                                                'data-s-69ebd0059': '',
                                                type: 'button',
                                                className: [
                                                  'theme-swatch',
                                                  {
                                                    'theme-swatch--active':
                                                      $.form.theme_accent === preset.value,
                                                  },
                                                ],
                                                style: {
                                                  '--swatch': preset.value,
                                                },
                                                'aria-label': preset.id,
                                                onClick: () => {
                                                  $.form.theme_accent = preset.value
                                                },
                                              })}
                                            />
                                          ))}
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="theme-swatch theme-swatch--custom"
                                            >
                                              {
                                                <input
                                                  {...ui.dom(
                                                    {
                                                      'data-s-69ebd0059': '',
                                                      type: 'color',
                                                      className: 'theme-swatch__input',
                                                      'aria-label': $.t(
                                                        'admin.settings.site.themeAccentCustom',
                                                      ),
                                                    },
                                                    ui.control(
                                                      'input',
                                                      'color',
                                                      $.form.theme_accent,
                                                      ($next: any) => {
                                                        $.form.theme_accent = $next
                                                      },
                                                      [],
                                                      undefined,
                                                    ),
                                                  )}
                                                />
                                              }
                                            </label>
                                          }
                                        </div>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-6"
                                        >
                                          {ui.text($.t('admin.settings.site.themeAccentHint'))}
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
                                          {ui.text($.t('admin.settings.site.siteSubtitle'))}
                                        </label>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t('admin.settings.site.siteSubtitlePlaceholder'),
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.form.site_subtitle,
                                              ($next: any) => {
                                                $.form.site_subtitle = $next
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
                                          {ui.text($.t('admin.settings.site.siteSubtitleHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.siteLogo'))}
                                    </label>
                                  }
                                  {
                                    <ImageUpload
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        mode: 'image',
                                        uploadLabel: $.t('admin.settings.site.uploadImage'),
                                        removeLabel: $.t('admin.settings.site.remove'),
                                        hint: $.t('admin.settings.site.logoHint'),
                                        maxSize: 300 * 1024,
                                        modelValue: $.form.site_logo,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.site_logo = $next
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.contactInfo'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'input',
                                          placeholder: $.t('admin.settings.site.contactInfoPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.contact_info,
                                          ($next: any) => {
                                            $.form.contact_info = $next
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
                                      {ui.text($.t('admin.settings.site.contactInfoHint'))}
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
                            hidden: !($.activeTopic === 'site'),
                            className: 'card settings-platform-card',
                          })}
                        >
                          {
                            <div data-s-69ebd0059="" className="settings-platform-card__header">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                      {ui.text($.t('admin.settings.site.sections.links.title'))}
                                    </h2>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.site.sections.links.description'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-69ebd0059=""
                              className="views-admin-settings-view__panel-52 card-body"
                            >
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.apiBaseUrl'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'views-admin-settings-view__field-6 input',
                                          placeholder: $.t('admin.settings.site.apiBaseUrlPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.form.api_base_url,
                                          ($next: any) => {
                                            $.form.api_base_url = $next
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
                                      {ui.text($.t('admin.settings.site.apiBaseUrlHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.docUrl'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'url',
                                          className: 'views-admin-settings-view__field-6 input',
                                          placeholder: $.t('admin.settings.site.docUrlPlaceholder'),
                                        },
                                        ui.control(
                                          'input',
                                          'url',
                                          $.form.doc_url,
                                          ($next: any) => {
                                            $.form.doc_url = $next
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
                                      {ui.text($.t('admin.settings.site.docUrlHint'))}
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
                            hidden: !($.activeTopic === 'layout'),
                            className: 'card settings-platform-card',
                          })}
                        >
                          {
                            <div data-s-69ebd0059="" className="settings-platform-card__header">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                      {ui.text($.t('admin.settings.site.sections.home.title'))}
                                    </h2>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.site.sections.home.description'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-69ebd0059=""
                              className="views-admin-settings-view__panel-52 card-body"
                            >
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.homeContent'))}
                                    </label>
                                  }
                                  {
                                    <LiquidTextarea
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          rows: '6',
                                          className: 'views-admin-settings-view__field-6 input',
                                          placeholder: $.t('admin.settings.site.homeContentPlaceholder'),
                                        },
                                        ui.control(
                                          'textarea',
                                          '',
                                          $.form.home_content,
                                          ($next: any) => {
                                            $.form.home_content = $next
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
                                      {ui.text($.t('admin.settings.site.homeContentHint'))}
                                    </p>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-27"
                                    >
                                      {ui.text($.t('admin.settings.site.homeContentIframeWarning'))}
                                    </p>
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
                                          {ui.text($.t('admin.settings.site.compactHome'))}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.site.compactHomeHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        'data-testid': 'compact-home-toggle',
                                        modelValue: $.form.compact_home_enabled,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.compact_home_enabled = $next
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
                                        <label
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__label-2"
                                        >
                                          {ui.text($.t('admin.settings.site.hideCcsImportButton'))}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.site.hideCcsImportButtonHint'))}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        modelValue: $.form.hide_ccs_import_button,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.hide_ccs_import_button = $next
                                        },
                                      })}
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
                            hidden: !($.activeTopic === 'layout'),
                            className: 'card settings-platform-card',
                          })}
                        >
                          {
                            <div data-s-69ebd0059="" className="settings-platform-card__header">
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                                      {ui.text($.t('admin.settings.site.sections.tables.title'))}
                                    </h2>
                                  }
                                  {
                                    <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                                      {ui.text($.t('admin.settings.site.sections.tables.description'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div
                              data-s-69ebd0059=""
                              className="views-admin-settings-view__panel-52 card-body"
                            >
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-32">
                                  {
                                    <h3 data-s-69ebd0059="" className="views-admin-settings-view__text-2">
                                      {ui.text($.t('admin.settings.site.tablePreferencesTitle'))}
                                    </h3>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-16"
                                    >
                                      {ui.text($.t('admin.settings.site.tablePreferencesDescription'))}
                                    </p>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-116">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <label
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-3"
                                            >
                                              {ui.text($.t('admin.settings.site.tableDefaultPageSize'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'number',
                                                  min: '5',
                                                  max: '1000',
                                                  step: '1',
                                                  className: 'views-admin-settings-view__field-24 input',
                                                },
                                                ui.control(
                                                  'input',
                                                  'number',
                                                  $.form.table_default_page_size,
                                                  ($next: any) => {
                                                    $.form.table_default_page_size = $next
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
                                              {ui.text($.t('admin.settings.site.tableDefaultPageSizeHint'))}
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
                                              {ui.text($.t('admin.settings.site.tablePageSizeOptions'))}
                                            </label>
                                          }
                                          {
                                            <LiquidInput
                                              {...ui.dom(
                                                {
                                                  'data-s-69ebd0059': '',
                                                  type: 'text',
                                                  className: 'views-admin-settings-view__field-6 input',
                                                  placeholder: $.t(
                                                    'admin.settings.site.tablePageSizeOptionsPlaceholder',
                                                  ),
                                                },
                                                ui.control(
                                                  'input',
                                                  'text',
                                                  $.tablePageSizeOptionsInput,
                                                  ($next: any) => {
                                                    $.tablePageSizeOptionsInput = $next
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
                                              {ui.text($.t('admin.settings.site.tablePageSizeOptionsHint'))}
                                            </p>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="views-admin-settings-view__label-3">
                                      {ui.text($.t('admin.settings.site.customEndpoints.title'))}
                                    </label>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-18"
                                    >
                                      {ui.text($.t('admin.settings.site.customEndpoints.description'))}
                                    </p>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-69">
                                      {ui.list($.form.custom_endpoints, (ep, index) => (
                                        <div
                                          key={index}
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-19"
                                        >
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-28"
                                            >
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-4"
                                                >
                                                  {ui.text(
                                                    $.t('admin.settings.site.customEndpoints.itemLabel', {
                                                      n: index + 1,
                                                    }),
                                                  )}
                                                </span>
                                              }
                                              {
                                                <LiquidButton
                                                  {...ui.props({
                                                    'data-s-69ebd0059': '',
                                                    variant: 'ghost',
                                                    type: 'button',
                                                    className: 'views-admin-settings-view__action-23',
                                                    onClick: () => {
                                                      $.removeEndpoint(index)
                                                    },
                                                  })}
                                                >
                                                  {
                                                    <svg
                                                      {...ui.dom({
                                                        'data-s-69ebd0059': '',
                                                        className: 'views-admin-settings-view__icon-3',
                                                        fill: 'none',
                                                        viewBox: '0 0 24 24',
                                                        stroke: 'currentColor',
                                                        strokeWidth: '2',
                                                      })}
                                                    >
                                                      {
                                                        <path
                                                          data-s-69ebd0059=""
                                                          strokeLinecap="round"
                                                          strokeLinejoin="round"
                                                          d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"
                                                        />
                                                      }
                                                    </svg>
                                                  }
                                                </LiquidButton>
                                              }
                                            </div>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__panel-117"
                                            >
                                              {
                                                <div data-s-69ebd0059="">
                                                  {
                                                    <label
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__label-5"
                                                    >
                                                      {ui.text(
                                                        $.t('admin.settings.site.customEndpoints.name'),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'text',
                                                          className:
                                                            'views-admin-settings-view__field-22 input',
                                                          placeholder: $.t(
                                                            'admin.settings.site.customEndpoints.namePlaceholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          ep.name,
                                                          ($next: any) => {
                                                            ep.name = $next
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
                                                      className="views-admin-settings-view__label-5"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.site.customEndpoints.endpointUrl',
                                                        ),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'url',
                                                          className:
                                                            'views-admin-settings-view__field-6 input',
                                                          placeholder: $.t(
                                                            'admin.settings.site.customEndpoints.endpointUrlPlaceholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'url',
                                                          ep.endpoint,
                                                          ($next: any) => {
                                                            ep.endpoint = $next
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
                                                <div
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__panel-118"
                                                >
                                                  {
                                                    <label
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__label-5"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.site.customEndpoints.descriptionLabel',
                                                        ),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidInput
                                                      {...ui.dom(
                                                        {
                                                          'data-s-69ebd0059': '',
                                                          type: 'text',
                                                          className:
                                                            'views-admin-settings-view__field-22 input',
                                                          placeholder: $.t(
                                                            'admin.settings.site.customEndpoints.descriptionPlaceholder',
                                                          ),
                                                        },
                                                        ui.control(
                                                          'input',
                                                          'text',
                                                          ep.description,
                                                          ($next: any) => {
                                                            ep.description = $next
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
                                      ))}
                                    </div>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        className: 'views-admin-settings-view__action-24',
                                        onClick: $.addEndpoint,
                                      })}
                                    >
                                      {
                                        <svg
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            className: 'views-admin-settings-view__icon-3',
                                            fill: 'none',
                                            viewBox: '0 0 24 24',
                                            stroke: 'currentColor',
                                            strokeWidth: '2',
                                          })}
                                        >
                                          {
                                            <path
                                              data-s-69ebd0059=""
                                              strokeLinecap="round"
                                              strokeLinejoin="round"
                                              d="M12 4v16m8-8H4"
                                            />
                                          }
                                        </svg>
                                      }{' '}
                                      {ui.text($.t('admin.settings.site.customEndpoints.add'))}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.isTabVisible('features') ? (
                <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                  {$.settingsSection === 'feature-affiliate' ? (
                    <div data-s-69ebd0059="" className="card">
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-4">
                          {
                            <h2 data-s-69ebd0059="" className="views-admin-settings-view__heading">
                              {ui.text($.t('admin.settings.features.affiliate.title'))}
                            </h2>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description">
                              {ui.text($.t('admin.settings.features.affiliate.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-15 card-body">
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__form">
                              {
                                <section data-s-69ebd0059="" className="affiliate-settings__section">
                                  {
                                    <div data-s-69ebd0059="">
                                      {
                                        <h3
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__heading-2"
                                        >
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.bindingRewards.title'),
                                          )}
                                        </h3>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-21"
                                        >
                                          {ui.text(
                                            $.t(
                                              'admin.settings.features.affiliate.bindingRewards.description',
                                            ),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="affiliate-settings__reward-grid">
                                      {ui.list(['inviter', 'invitee'] as const, (role) => (
                                        <fieldset
                                          key={role}
                                          data-s-69ebd0059=""
                                          className="affiliate-settings__reward-group"
                                        >
                                          {
                                            <legend
                                              data-s-69ebd0059=""
                                              className="affiliate-settings__subtitle"
                                            >
                                              {ui.text(
                                                $.t(
                                                  `admin.settings.features.affiliate.bindingRewards.${role}Title`,
                                                ),
                                              )}
                                            </legend>
                                          }
                                          {
                                            <div
                                              data-s-69ebd0059=""
                                              className="affiliate-settings__field-grid"
                                            >
                                              {
                                                <div data-s-69ebd0059="">
                                                  {
                                                    <label
                                                      {...ui.dom({
                                                        'data-s-69ebd0059': '',
                                                        className: 'input-label',
                                                        htmlFor: `affiliate-${role}-points`,
                                                      })}
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.bindingRewards.points',
                                                        ),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidTextField
                                                      {...ui.props({
                                                        'data-s-69ebd0059': '',
                                                        id: `affiliate-${role}-points`,
                                                        className: 'input',
                                                        type: 'number',
                                                        min: '0',
                                                        max: '1000000000',
                                                        step: 'any',
                                                        value:
                                                          $.form[`affiliate_${role}_binding_reward_points`],
                                                        onInput: ($event: any) => {
                                                          $.form[`affiliate_${role}_binding_reward_points`] =
                                                            Number(($event.target as HTMLInputElement).value)
                                                        },
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              }
                                              {
                                                <div data-s-69ebd0059="">
                                                  {
                                                    <label
                                                      {...ui.dom({
                                                        'data-s-69ebd0059': '',
                                                        className: 'input-label',
                                                        htmlFor: `affiliate-${role}-validity-days`,
                                                      })}
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.bindingRewards.validityDays',
                                                        ),
                                                      )}
                                                    </label>
                                                  }
                                                  {
                                                    <LiquidTextField
                                                      {...ui.props({
                                                        'data-s-69ebd0059': '',
                                                        id: `affiliate-${role}-validity-days`,
                                                        className: 'input',
                                                        type: 'number',
                                                        min: '1',
                                                        max: '3650',
                                                        step: '1',
                                                        value:
                                                          $.form[
                                                            `affiliate_${role}_binding_reward_validity_days`
                                                          ],
                                                        onInput: ($event: any) => {
                                                          $.form[
                                                            `affiliate_${role}_binding_reward_validity_days`
                                                          ] = Number(
                                                            ($event.target as HTMLInputElement).value,
                                                          )
                                                        },
                                                      })}
                                                    />
                                                  }
                                                </div>
                                              }
                                            </div>
                                          }
                                        </fieldset>
                                      ))}
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.bindingRewards.hint'))}
                                    </p>
                                  }
                                </section>
                              }
                              {
                                <div data-s-69ebd0059="" className="affiliate-settings__section-heading">
                                  {
                                    <h3 data-s-69ebd0059="" className="views-admin-settings-view__heading-2">
                                      {ui.text($.t('admin.settings.features.affiliate.rechargeRebate.title'))}
                                    </h3>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-21"
                                    >
                                      {ui.text(
                                        $.t('admin.settings.features.affiliate.rechargeRebate.description'),
                                      )}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.rebateRate'))}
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
                                              step: '0.01',
                                              min: '0',
                                              max: '100',
                                              className: 'views-admin-settings-view__field-16 input',
                                              placeholder: '20',
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.form.affiliate_rebate_rate,
                                              ($next: any) => {
                                                $.form.affiliate_rebate_rate = $next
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
                                          className="views-admin-settings-view__text-21"
                                        >
                                          {'%'}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.rebateRateHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.freezeHours'))}
                                    </label>
                                  }
                                  {
                                    <div
                                      data-s-69ebd0059=""
                                      className="payment-fixed-contract"
                                      data-testid="affiliate-freeze-hours-fixed"
                                    >
                                      {<strong data-s-69ebd0059="">{'168'}</strong>}
                                      {
                                        <span data-s-69ebd0059="">
                                          {ui.text($.t('admin.settings.features.affiliate.hoursUnit'))}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.freezeHoursDesc'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.durationDays'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'number',
                                          step: '1',
                                          min: '0',
                                          max: '3650',
                                          className: 'input',
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.affiliate_rebate_duration_days,
                                          ($next: any) => {
                                            $.form.affiliate_rebate_duration_days = $next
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
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.durationDaysDesc'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.perInviteeCap'))}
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
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.affiliate_rebate_per_invitee_cap,
                                          ($next: any) => {
                                            $.form.affiliate_rebate_per_invitee_cap = $next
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
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.perInviteeCapDesc'))}
                                    </p>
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
                                          className="views-admin-settings-view__label-4"
                                        >
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.adminRechargeEnabled'),
                                          )}
                                        </label>
                                      }
                                      {
                                        <p
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-21"
                                        >
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.adminRechargeEnabledHint'),
                                          )}
                                        </p>
                                      }
                                    </div>
                                  }
                                  {
                                    <Toggle
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        modelValue: $.form.affiliate_admin_recharge_enabled,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.affiliate_admin_recharge_enabled = $next
                                        },
                                      })}
                                    />
                                  }
                                </div>
                              }
                              {
                                <section data-s-69ebd0059="" className="affiliate-settings__section">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-28">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__heading-2"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.features.affiliate.backfill.title'),
                                              )}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-21"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.features.affiliate.backfill.description'),
                                              )}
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
                                            type: 'button',
                                            className: '',
                                            disabled:
                                              $.affiliateBackfill.loading || $.affiliateBackfillActive,
                                            onClick: $.previewAffiliateBackfill,
                                          })}
                                        >
                                          {
                                            <Icon
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                name: 'refresh',
                                                size: 'sm',
                                              })}
                                            />
                                          }{' '}
                                          {ui.text($.t('admin.settings.features.affiliate.backfill.preview'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {$.affiliateBackfill.preview ? (
                                    <div data-s-69ebd0059="" className="affiliate-settings__backfill-summary">
                                      {
                                        <span data-s-69ebd0059="">
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.backfill.relations', {
                                              count: $.affiliateBackfill.preview.eligible_relations,
                                            }),
                                          )}
                                        </span>
                                      }
                                      {
                                        <span data-s-69ebd0059="">
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.backfill.inviterTotal', {
                                              count: $.affiliateBackfill.preview.estimated_inviter_grants,
                                              points: $.affiliateBackfill.preview.estimated_inviter_points,
                                            }),
                                          )}
                                        </span>
                                      }
                                      {
                                        <span data-s-69ebd0059="">
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.backfill.inviteeTotal', {
                                              count: $.affiliateBackfill.preview.estimated_invitee_grants,
                                              points: $.affiliateBackfill.preview.estimated_invitee_points,
                                            }),
                                          )}
                                        </span>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            size: 'sm',
                                            type: 'button',
                                            className: '',
                                            disabled:
                                              $.affiliateBackfill.preview.eligible_relations <= 0 ||
                                              $.affiliateBackfillActive,
                                            onClick: $.confirmAffiliateBackfill,
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.features.affiliate.backfill.start'))}
                                        </LiquidButton>
                                      }
                                    </div>
                                  ) : null}
                                  {$.affiliateBackfill.run ? (
                                    <div
                                      data-s-69ebd0059=""
                                      className="affiliate-settings__backfill-progress"
                                      role="status"
                                      aria-live="polite"
                                    >
                                      {
                                        <div data-s-69ebd0059="" className="affiliate-settings__progress-row">
                                          {
                                            <span data-s-69ebd0059="">
                                              {ui.text(
                                                $.t(
                                                  `admin.settings.features.affiliate.backfill.status.${$.affiliateBackfill.run.status}`,
                                                ),
                                              )}
                                            </span>
                                          }
                                          {
                                            <span data-s-69ebd0059="">
                                              {ui.text($.affiliateBackfill.run.processed_relations)}
                                              {' / '}
                                              {ui.text($.affiliateBackfill.run.eligible_relations)}
                                            </span>
                                          }
                                        </div>
                                      }
                                      {
                                        <progress
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            value: $.affiliateBackfill.run.processed_relations,
                                            max: Math.max($.affiliateBackfill.run.eligible_relations, 1),
                                            className: 'affiliate-settings__progress',
                                          })}
                                        />
                                      }
                                      {$.affiliateBackfill.run.error_message ? (
                                        <p data-s-69ebd0059="" className="affiliate-settings__error">
                                          {ui.text($.affiliateBackfill.run.error_message)}
                                        </p>
                                      ) : null}
                                    </div>
                                  ) : null}
                                </section>
                              }
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-130">
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-28">
                                      {
                                        <div data-s-69ebd0059="">
                                          {
                                            <h3
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__heading-2"
                                            >
                                              {ui.text(
                                                $.t('admin.settings.features.affiliate.customUsers.title'),
                                              )}
                                            </h3>
                                          }
                                          {
                                            <p
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__description-21"
                                            >
                                              {ui.text(
                                                $.t(
                                                  'admin.settings.features.affiliate.customUsers.description',
                                                ),
                                              )}
                                            </p>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            size: 'sm',
                                            type: 'button',
                                            className: '',
                                            onClick: () => {
                                              $.openAffiliateModal(null)
                                            },
                                          })}
                                        >
                                          {' + '}
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.customUsers.addButton'),
                                          )}
                                        </LiquidButton>
                                      }
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-20">
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'views-admin-settings-view__field-3 input',
                                              placeholder: $.t(
                                                'admin.settings.features.affiliate.customUsers.searchPlaceholder',
                                              ),
                                              onInput: $.onAffiliateSearchInput,
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.affiliateState.search,
                                              ($next: any) => {
                                                $.affiliateState.search = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {$.affiliateState.selected.length > 0 ? (
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'outline',
                                            size: 'sm',
                                            type: 'button',
                                            className: '',
                                            onClick: $.openAffiliateBatchModal,
                                          })}
                                        >
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.customUsers.batchButton', {
                                              count: $.affiliateState.selected.length,
                                            }),
                                          )}
                                        </LiquidButton>
                                      ) : null}
                                    </div>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-131">
                                      {
                                        <table
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__table-2"
                                        >
                                          {
                                            <thead
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__header"
                                            >
                                              {
                                                <tr data-s-69ebd0059="">
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-7"
                                                    >
                                                      {
                                                        <LiquidCheckboxField
                                                          {...ui.props({
                                                            'data-s-69ebd0059': '',
                                                            type: 'checkbox',
                                                            checked:
                                                              $.affiliateState.entries.length > 0 &&
                                                              $.affiliateState.selected.length ===
                                                                $.affiliateState.entries.length,
                                                            onNativeChange: $.toggleAffiliateSelectAll,
                                                          })}
                                                        />
                                                      }
                                                    </th>
                                                  }
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-8"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.col.email',
                                                        ),
                                                      )}
                                                    </th>
                                                  }
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-8"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.col.username',
                                                        ),
                                                      )}
                                                    </th>
                                                  }
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-8"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.col.code',
                                                        ),
                                                      )}
                                                    </th>
                                                  }
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-8"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.col.rate',
                                                        ),
                                                      )}
                                                    </th>
                                                  }
                                                  {
                                                    <th
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__heading-8"
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.col.actions',
                                                        ),
                                                      )}
                                                    </th>
                                                  }
                                                </tr>
                                              }
                                            </thead>
                                          }
                                          {
                                            <tbody
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__body"
                                            >
                                              {$.affiliateState.loading ? (
                                                <tr data-s-69ebd0059="">
                                                  {
                                                    <td
                                                      {...ui.dom({
                                                        'data-s-69ebd0059': '',
                                                        colSpan: '6',
                                                        className: 'views-admin-settings-view__cell-3',
                                                      })}
                                                    >
                                                      {ui.text($.t('common.loading'))}
                                                    </td>
                                                  }
                                                </tr>
                                              ) : $.affiliateState.entries.length === 0 ? (
                                                <tr data-s-69ebd0059="">
                                                  {
                                                    <td
                                                      {...ui.dom({
                                                        'data-s-69ebd0059': '',
                                                        colSpan: '6',
                                                        className: 'views-admin-settings-view__cell-3',
                                                      })}
                                                    >
                                                      {ui.text(
                                                        $.t(
                                                          'admin.settings.features.affiliate.customUsers.empty',
                                                        ),
                                                      )}
                                                    </td>
                                                  }
                                                </tr>
                                              ) : null}
                                              {ui.list($.affiliateState.entries, (entry) => (
                                                <tr key={entry.user_id} data-s-69ebd0059="">
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-4"
                                                    >
                                                      {
                                                        <LiquidCheckboxField
                                                          {...ui.props({
                                                            'data-s-69ebd0059': '',
                                                            type: 'checkbox',
                                                            checked: $.affiliateState.selected.includes(
                                                              entry.user_id,
                                                            ),
                                                            onNativeChange: () => {
                                                              $.toggleAffiliateSelect(entry.user_id)
                                                            },
                                                          })}
                                                        />
                                                      }
                                                    </td>
                                                  }
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-5"
                                                    >
                                                      {ui.text(entry.email)}
                                                    </td>
                                                  }
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-6"
                                                    >
                                                      {ui.text(entry.username)}
                                                    </td>
                                                  }
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-7"
                                                    >
                                                      {ui.text(entry.aff_code)}{' '}
                                                      {entry.aff_code_custom ? (
                                                        <span
                                                          data-s-69ebd0059=""
                                                          className="views-admin-settings-view__text-22"
                                                        >
                                                          {ui.text(
                                                            $.t(
                                                              'admin.settings.features.affiliate.customUsers.customBadge',
                                                            ),
                                                          )}
                                                        </span>
                                                      ) : null}
                                                    </td>
                                                  }
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-8"
                                                    >
                                                      {entry.aff_rebate_rate_percent != null ? (
                                                        <span data-s-69ebd0059="">
                                                          {ui.text(entry.aff_rebate_rate_percent)}
                                                          {'%'}
                                                        </span>
                                                      ) : (
                                                        <span
                                                          data-s-69ebd0059=""
                                                          className="views-admin-settings-view__text-10"
                                                        >
                                                          {ui.text(
                                                            $.t(
                                                              'admin.settings.features.affiliate.customUsers.useGlobal',
                                                            ),
                                                          )}
                                                        </span>
                                                      )}
                                                    </td>
                                                  }
                                                  {
                                                    <td
                                                      data-s-69ebd0059=""
                                                      className="views-admin-settings-view__cell-8"
                                                    >
                                                      {
                                                        <div
                                                          data-s-69ebd0059=""
                                                          className="views-admin-settings-view__panel-14"
                                                        >
                                                          {
                                                            <LiquidButton
                                                              {...ui.props({
                                                                'data-s-69ebd0059': '',
                                                                variant: 'ghost',
                                                                type: 'button',
                                                                className:
                                                                  'views-admin-settings-view__action-30',
                                                                onClick: () => {
                                                                  $.openAffiliateModal(entry)
                                                                },
                                                              })}
                                                            >
                                                              {ui.text($.t('common.edit'))}
                                                            </LiquidButton>
                                                          }
                                                          {
                                                            <LiquidButton
                                                              {...ui.props({
                                                                'data-s-69ebd0059': '',
                                                                variant: 'ghost',
                                                                type: 'button',
                                                                className:
                                                                  'views-admin-settings-view__action-31',
                                                                onClick: () => {
                                                                  $.askResetAffiliateUser(entry)
                                                                },
                                                              })}
                                                            >
                                                              {ui.text($.t('common.delete'))}
                                                            </LiquidButton>
                                                          }
                                                        </div>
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
                                  {$.affiliateState.total > $.affiliateState.pageSize ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-132">
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-23"
                                        >
                                          {ui.text(
                                            $.t('admin.settings.features.affiliate.customUsers.totalLabel', {
                                              total: $.affiliateState.total,
                                            }),
                                          )}
                                        </span>
                                      }
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-14"
                                        >
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'outline',
                                                size: 'sm',
                                                type: 'button',
                                                className: '',
                                                disabled: $.affiliateState.page <= 1,
                                                onClick: () => {
                                                  $.changeAffiliatePage($.affiliateState.page - 1)
                                                },
                                              })}
                                            >
                                              {ui.text($.t('pagination.previous'))}
                                            </LiquidButton>
                                          }
                                          {
                                            <span
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__text-23"
                                            >
                                              {ui.text($.affiliateState.page)}
                                              {' / '}
                                              {ui.text(
                                                Math.max(
                                                  1,
                                                  Math.ceil(
                                                    $.affiliateState.total / $.affiliateState.pageSize,
                                                  ),
                                                ),
                                              )}
                                            </span>
                                          }
                                          {
                                            <LiquidButton
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'outline',
                                                size: 'sm',
                                                type: 'button',
                                                className: '',
                                                disabled:
                                                  $.affiliateState.page >=
                                                  Math.ceil(
                                                    $.affiliateState.total / $.affiliateState.pageSize,
                                                  ),
                                                onClick: () => {
                                                  $.changeAffiliatePage($.affiliateState.page + 1)
                                                },
                                              })}
                                            >
                                              {ui.text($.t('pagination.next'))}
                                            </LiquidButton>
                                          }
                                        </div>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.settingsSection === 'feature-affiliate' && $.affiliateModal.open ? (
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        className: 'views-admin-settings-view__panel-133',
                        onClick: ui.event(['self'], $.closeAffiliateModal),
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-134 card-body">
                          {
                            <h3 data-s-69ebd0059="" className="views-admin-settings-view__heading-9">
                              {ui.text(
                                $.affiliateModal.mode === 'add'
                                  ? $.t('admin.settings.features.affiliate.modal.addTitle')
                                  : $.t('admin.settings.features.affiliate.modal.editTitle'),
                              )}
                            </h3>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-11">
                              {$.affiliateModal.mode === 'add' ? (
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.modal.userLabel'))}
                                    </label>
                                  }
                                  {$.affiliateModal.selectedUser ? (
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-135">
                                      {
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__field-22"
                                        >
                                          {
                                            <span
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__label-2"
                                            >
                                              {ui.text($.affiliateModal.selectedUser.email)}
                                            </span>
                                          }
                                          {
                                            <span
                                              data-s-69ebd0059=""
                                              className="views-admin-settings-view__text-24"
                                            >
                                              {'('}
                                              {ui.text($.affiliateModal.selectedUser.username)}
                                              {')'}
                                            </span>
                                          }
                                        </div>
                                      }
                                      {
                                        <LiquidButton
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            variant: 'ghost',
                                            type: 'button',
                                            className: 'views-admin-settings-view__action-32',
                                            title: $.t('admin.settings.features.affiliate.modal.changeUser'),
                                            onClick: $.clearSelectedAffiliateUser,
                                          })}
                                        >
                                          {' × '}
                                        </LiquidButton>
                                      }
                                    </div>
                                  ) : (
                                    <>
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'text',
                                              className: 'input',
                                              placeholder: $.t(
                                                'admin.settings.features.affiliate.modal.userPlaceholder',
                                              ),
                                              onInput: $.onAffiliateUserSearchInput,
                                            },
                                            ui.control(
                                              'input',
                                              'text',
                                              $.affiliateModal.userQuery,
                                              ($next: any) => {
                                                $.affiliateModal.userQuery = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {$.affiliateModal.userResults.length > 0 ? (
                                        <div
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__panel-136 dropdown dropdown--menu"
                                        >
                                          {ui.list($.affiliateModal.userResults, (u) => (
                                            <LiquidButton
                                              key={u.id}
                                              {...ui.props({
                                                'data-s-69ebd0059': '',
                                                variant: 'ghost',
                                                type: 'button',
                                                className:
                                                  'views-admin-settings-view__action-33 dropdown-item',
                                                onClick: () => {
                                                  $.selectAffiliateUser(u)
                                                },
                                              })}
                                            >
                                              {ui.text(u.email)}{' '}
                                              {
                                                <span
                                                  data-s-69ebd0059=""
                                                  className="views-admin-settings-view__label-14"
                                                >
                                                  {'('}
                                                  {ui.text(u.username)}
                                                  {')'}
                                                </span>
                                              }
                                            </LiquidButton>
                                          ))}
                                        </div>
                                      ) : null}
                                    </>
                                  )}
                                </div>
                              ) : (
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.modal.userLabel'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom({
                                        'data-s-69ebd0059': '',
                                        type: 'text',
                                        className: 'input',
                                        value: $.affiliateModal.editingEntry
                                          ? $.affiliateModal.editingEntry.email
                                          : '',
                                        disabled: true,
                                      })}
                                    />
                                  }
                                </div>
                              )}
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.modal.codeLabel'))}
                                    </label>
                                  }
                                  {
                                    <LiquidInput
                                      {...ui.dom(
                                        {
                                          'data-s-69ebd0059': '',
                                          type: 'text',
                                          className: 'views-admin-settings-view__field-26 input',
                                          placeholder: $.t(
                                            'admin.settings.features.affiliate.modal.codePlaceholder',
                                          ),
                                          maxLength: '32',
                                        },
                                        ui.control(
                                          'input',
                                          'text',
                                          $.affiliateModal.code,
                                          ($next: any) => {
                                            $.affiliateModal.code = $next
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
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.modal.codeHint'))}
                                    </p>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.features.affiliate.modal.rateLabel'))}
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
                                              step: '0.01',
                                              min: '0',
                                              max: '100',
                                              className: 'views-admin-settings-view__field-16 input',
                                              placeholder: $.t(
                                                'admin.settings.features.affiliate.modal.ratePlaceholder',
                                              ),
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.affiliateModal.rate,
                                              ($next: any) => {
                                                $.affiliateModal.rate = $next
                                              },
                                              [],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__text-21"
                                        >
                                          {'%'}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <p
                                      data-s-69ebd0059=""
                                      className="views-admin-settings-view__description-31"
                                    >
                                      {ui.text($.t('admin.settings.features.affiliate.modal.rateHint'))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-137">
                              {!$.affiliateModalCanSubmit ? (
                                <p data-s-69ebd0059="" className="views-admin-settings-view__description-7">
                                  {ui.text($.t('admin.settings.features.affiliate.modal.errorEmpty'))}
                                </p>
                              ) : (
                                <span data-s-69ebd0059="" />
                              )}
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-12">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        variant: 'outline',
                                        type: 'button',
                                        className: '',
                                        onClick: $.closeAffiliateModal,
                                      })}
                                    >
                                      {ui.text($.t('common.cancel'))}
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        type: 'button',
                                        className: '',
                                        disabled: $.affiliateModal.saving || !$.affiliateModalCanSubmit,
                                        onClick: $.submitAffiliateModal,
                                      })}
                                    >
                                      {ui.text(
                                        $.affiliateModal.saving ? $.t('common.saving') : $.t('common.save'),
                                      )}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                  {$.affiliateBatchModal.open ? (
                    <div
                      {...ui.dom({
                        'data-s-69ebd0059': '',
                        className: 'views-admin-settings-view__panel-133',
                        onClick: ui.event(['self'], () => {
                          $.affiliateBatchModal.open = false
                        }),
                      })}
                    >
                      {
                        <div data-s-69ebd0059="" className="views-admin-settings-view__panel-134 card-body">
                          {
                            <h3 data-s-69ebd0059="" className="views-admin-settings-view__heading-9">
                              {ui.text(
                                $.t('admin.settings.features.affiliate.batchModal.title', {
                                  count: $.affiliateState.selected.length,
                                }),
                              )}
                            </h3>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description-33">
                              {ui.text($.t('admin.settings.features.affiliate.batchModal.hint'))}
                            </p>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-103">
                              {
                                <LiquidInput
                                  {...ui.dom(
                                    {
                                      'data-s-69ebd0059': '',
                                      type: 'number',
                                      step: '0.01',
                                      min: '0',
                                      max: '100',
                                      className: 'views-admin-settings-view__field-16 input',
                                      placeholder: $.t(
                                        'admin.settings.features.affiliate.batchModal.placeholder',
                                      ),
                                    },
                                    ui.control(
                                      'input',
                                      'number',
                                      $.affiliateBatchModal.rate,
                                      ($next: any) => {
                                        $.affiliateBatchModal.rate = $next
                                      },
                                      [],
                                      undefined,
                                    ),
                                  )}
                                />
                              }
                              {
                                <span data-s-69ebd0059="" className="views-admin-settings-view__text-21">
                                  {'%'}
                                </span>
                              }
                            </div>
                          }
                          {
                            <p data-s-69ebd0059="" className="views-admin-settings-view__description-34">
                              {ui.text($.t('admin.settings.features.affiliate.batchModal.clearHint'))}
                            </p>
                          }
                          {
                            <div data-s-69ebd0059="" className="views-admin-settings-view__panel-138">
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    variant: 'outline',
                                    type: 'button',
                                    className: '',
                                    onClick: () => {
                                      $.affiliateBatchModal.open = false
                                    },
                                  })}
                                >
                                  {ui.text($.t('common.cancel'))}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-69ebd0059': '',
                                    type: 'button',
                                    className: '',
                                    disabled: $.affiliateBatchModal.saving,
                                    onClick: $.submitAffiliateBatchModal,
                                  })}
                                >
                                  {ui.text(
                                    $.affiliateBatchModal.saving ? $.t('common.saving') : $.t('common.save'),
                                  )}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  ) : null}
                </div>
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
                                    className: 'views-admin-settings-view__link-4',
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
                            <div
                              {...ui.dom({
                                'data-s-69ebd0059': '',
                                hidden: !($.activeTopic === 'rates'),
                                className: 'views-admin-settings-view__panel-141',
                              })}
                            >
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
                                    <div
                                      data-s-69ebd0059=""
                                      className="payment-fixed-contract"
                                      data-testid="payment-points-conversion"
                                    >
                                      {<strong data-s-69ebd0059="">{'1 RMB'}</strong>}
                                      {
                                        <Icon
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            name: 'arrowRight',
                                            size: 'sm',
                                          })}
                                        />
                                      }
                                      {
                                        <strong data-s-69ebd0059="">
                                          {ui.text($.t('admin.settings.payment.onePlatformPoint'))}
                                        </strong>
                                      }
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
                            <div
                              {...ui.dom({
                                'data-s-69ebd0059': '',
                                hidden: !($.activeTopic === 'orders'),
                                className: 'views-admin-settings-view__panel-142',
                              })}
                            >
                              {
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-143">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.maxPendingOrders'))}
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
                                        },
                                        ui.control(
                                          'input',
                                          'number',
                                          $.form.payment_max_pending_orders,
                                          ($next: any) => {
                                            $.form.payment_max_pending_orders = $next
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
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.loadBalanceStrategy'))}
                                    </label>
                                  }
                                  {
                                    <Select
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        options: $.loadBalanceOptions,
                                        className: 'views-admin-settings-view__field-24',
                                        modelValue: $.form.payment_load_balance_strategy,
                                        onUpdateModelValue: ($next: any) => {
                                          $.form.payment_load_balance_strategy = $next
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
                                      {ui.text($.t('admin.settings.payment.cancelRateLimit'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-14">
                                      {
                                        <LiquidSwitch
                                          checked={Boolean($.form.payment_cancel_rate_limit_enabled)}
                                          onCheckedChange={(checked) => { $.form.payment_cancel_rate_limit_enabled = checked }}
                                        />
                                      }
                                      {
                                        <Select
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            options: $.cancelRateLimitModeOptions,
                                            className: 'views-admin-settings-view__field-27',
                                            disabled: !$.form.payment_cancel_rate_limit_enabled,
                                            modelValue: $.form.payment_cancel_rate_limit_window_mode,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.payment_cancel_rate_limit_window_mode = $next
                                            },
                                          })}
                                        />
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            className: [
                                              'views-admin-settings-view__text-29',
                                              $.form.payment_cancel_rate_limit_enabled
                                                ? 'views-admin-settings-view__text-30'
                                                : 'views-admin-settings-view__text-31',
                                            ],
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.payment.cancelRateLimitEvery'))}
                                        </span>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'number',
                                              min: '1',
                                              required: true,
                                              className: 'views-admin-settings-view__field-28 input',
                                              disabled: !$.form.payment_cancel_rate_limit_enabled,
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.form.payment_cancel_rate_limit_window,
                                              ($next: any) => {
                                                $.form.payment_cancel_rate_limit_window = $next
                                              },
                                              ['number'],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <Select
                                          {...ui.props({
                                            'data-s-69ebd0059': '',
                                            options: $.cancelRateLimitUnitOptions,
                                            className: 'views-admin-settings-view__panel-143',
                                            disabled: !$.form.payment_cancel_rate_limit_enabled,
                                            modelValue: $.form.payment_cancel_rate_limit_unit,
                                            onUpdateModelValue: ($next: any) => {
                                              $.form.payment_cancel_rate_limit_unit = $next
                                            },
                                          })}
                                        />
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            className: [
                                              'views-admin-settings-view__text-29',
                                              $.form.payment_cancel_rate_limit_enabled
                                                ? 'views-admin-settings-view__text-30'
                                                : 'views-admin-settings-view__text-31',
                                            ],
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.payment.cancelRateLimitAllowMax'))}
                                        </span>
                                      }
                                      {
                                        <LiquidInput
                                          {...ui.dom(
                                            {
                                              'data-s-69ebd0059': '',
                                              type: 'number',
                                              min: '1',
                                              required: true,
                                              className: 'views-admin-settings-view__field-28 input',
                                              disabled: !$.form.payment_cancel_rate_limit_enabled,
                                            },
                                            ui.control(
                                              'input',
                                              'number',
                                              $.form.payment_cancel_rate_limit_max,
                                              ($next: any) => {
                                                $.form.payment_cancel_rate_limit_max = $next
                                              },
                                              ['number'],
                                              undefined,
                                            ),
                                          )}
                                        />
                                      }
                                      {
                                        <span
                                          {...ui.dom({
                                            'data-s-69ebd0059': '',
                                            className: [
                                              'views-admin-settings-view__text-29',
                                              $.form.payment_cancel_rate_limit_enabled
                                                ? 'views-admin-settings-view__text-30'
                                                : 'views-admin-settings-view__text-31',
                                            ],
                                          })}
                                        >
                                          {ui.text($.t('admin.settings.payment.cancelRateLimitTimes'))}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.alipayForceQRCode'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-14">
                                      {
                                        <LiquidSwitch
                                          checked={Boolean($.form.payment_alipay_force_qrcode)}
                                          onCheckedChange={(checked) => { $.form.payment_alipay_force_qrcode = checked }}
                                        />
                                      }
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text($.t('admin.settings.payment.alipayForceQRCodeHint'))}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
                              {
                                <div data-s-69ebd0059="">
                                  {
                                    <label data-s-69ebd0059="" className="input-label">
                                      {ui.text($.t('admin.settings.payment.alipayMobilePrecreateDeepLink'))}
                                    </label>
                                  }
                                  {
                                    <div data-s-69ebd0059="" className="views-admin-settings-view__panel-14">
                                      {
                                        <LiquidSwitch
                                          checked={Boolean($.form.payment_alipay_mobile_precreate_deep_link)}
                                          onCheckedChange={(checked) => { $.form.payment_alipay_mobile_precreate_deep_link = checked }}
                                        />
                                      }
                                      {
                                        <span
                                          data-s-69ebd0059=""
                                          className="views-admin-settings-view__description-5"
                                        >
                                          {ui.text(
                                            $.t('admin.settings.payment.alipayMobilePrecreateDeepLinkHint'),
                                          )}
                                        </span>
                                      }
                                    </div>
                                  }
                                </div>
                              }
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
                                <div data-s-69ebd0059="" className="views-admin-settings-view__panel-144">
                                  {ui.list($.allPaymentTypes, (pt) => (
                                    <LiquidButton
                                      key={pt.value}
                                      {...ui.props({
                                        'data-s-69ebd0059': '',
                                        variant: 'ghost',
                                        type: 'button',
                                        onClick: () => {
                                          $.togglePaymentType(pt.value)
                                        },
                                        className: [
                                          'views-admin-settings-view__action-40',
                                          $.isPaymentTypeEnabled(pt.value)
                                            ? 'views-admin-settings-view__action-41'
                                            : 'views-admin-settings-view__action-42',
                                        ],
                                      })}
                                    >
                                      {ui.text(pt.label)}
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
                                        className: 'views-admin-settings-view__link-5',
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
          {
            <ConfirmDialog
              {...ui.props({
                'data-s-69ebd0059': '',
                show: $.affiliateConfirmDialog.show,
                title: $.affiliateConfirmDialog.title,
                message: $.affiliateConfirmDialog.message,
                confirmText: $.affiliateConfirmDialog.confirmText,
                danger: true,
                onConfirm: $.handleAffiliateConfirm,
                onCancel: $.cancelAffiliateConfirm,
              })}
            />
          }
          {<TotpStepUpDialog {...ui.props({ 'data-s-69ebd0059': '', controller: $.settingsStepUp })} />}
        </div>
      }
    </AppLayout>
  )
})
