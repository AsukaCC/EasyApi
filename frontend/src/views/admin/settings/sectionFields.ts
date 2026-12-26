import { AUTH_SOURCE_DEFAULT_FIELDS, type UpdateSettingsRequest } from '@/api/admin/settings'

// A field may have only one editor. Dynamic auth-source defaults belong to access.
export const SETTINGS_SECTION_FIELDS = {
  platform: new Set<keyof UpdateSettingsRequest>([
    'site_name',
    'theme_accent',
    'site_logo',
    'site_subtitle',
    'api_base_url',
    'contact_info',
    'doc_url',
    'home_content',
    'compact_home_enabled',
    'hide_ccs_import_button',
    'table_default_page_size',
    'table_page_size_options',
    'custom_endpoints',
    'backend_mode_enabled',
  ]),
  access: new Set<keyof UpdateSettingsRequest>([
    ...AUTH_SOURCE_DEFAULT_FIELDS,
    'registration_enabled',
    'email_verify_enabled',
    'registration_email_suffix_whitelist',
    'registration_email_domain_quota_enabled',
    'promo_code_enabled',
    'invitation_code_enabled',
    'password_reset_enabled',
    'frontend_url',
    'session_binding_enabled',
    'step_up_enabled',
    'audit_log_retention_days',
    'default_balance',
    'default_concurrency',
    'default_user_rpm_limit',
    'default_platform_quotas',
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
    'github_oauth_enabled',
    'github_oauth_client_id',
    'github_oauth_client_secret',
    'google_oauth_enabled',
    'google_oauth_client_id',
    'google_oauth_client_secret',
    'github_oauth_redirect_url',
    'github_oauth_frontend_redirect_url',
    'google_oauth_redirect_url',
    'google_oauth_frontend_redirect_url',
  ]),
  payment: new Set<keyof UpdateSettingsRequest>([
    'wechat_connect_mp_enabled',
    'wechat_connect_mp_app_id',
    'wechat_connect_mp_app_secret',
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
  ]),
  operations: new Set<keyof UpdateSettingsRequest>([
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

export type SettingsSection = keyof typeof SETTINGS_SECTION_FIELDS

function ownsField(section: SettingsSection, key: string): boolean {
  return SETTINGS_SECTION_FIELDS[section].has(key as keyof UpdateSettingsRequest)
}

export function pickSectionPayload(
  payload: UpdateSettingsRequest,
  section: SettingsSection,
): UpdateSettingsRequest {
  return Object.fromEntries(Object.entries(payload).filter(([key]) => ownsField(section, key))) as UpdateSettingsRequest
}

// A settings save returns the whole system document. Hydrate only the editor
// that submitted it and never inject unknown fields into the reactive form.
export function applySectionResponse(form: object, response: object, section?: SettingsSection) {
  const target = form as Record<string, unknown>
  for (const [key, value] of Object.entries(response)) {
    if (value == null || !Object.prototype.hasOwnProperty.call(form, key)) continue
    if (section && !ownsField(section, key.replace(/_configured$/, ''))) continue
    target[key] = value
  }
}
