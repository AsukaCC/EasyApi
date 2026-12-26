import { describe, expect, it } from 'vitest'
import { SETTINGS_SECTION_FIELDS } from '@/views/admin/settings/sectionFields'

describe('account security settings', () => {
  it('only offers credentials for the supported external sign-ins', () => {
    const access = [...SETTINGS_SECTION_FIELDS.access]
    expect(access).toContain('google_oauth_client_id')
    expect(access).toContain('google_oauth_client_secret')
    expect(access).toContain('google_oauth_redirect_url')
    expect(access.filter(name => /^(dingtalk_|oidc_|passkey_|totp_|wechat_)/.test(name))).toEqual([])
    expect(access).not.toContain('force_email_on_third_party_signup')
    expect(access).toContain('step_up_enabled')
  })

  it('keeps WeChat MP credentials in the payments section', () => {
    expect([...SETTINGS_SECTION_FIELDS.payment].filter(name => name.startsWith('wechat_connect_')))
      .toEqual(['wechat_connect_mp_enabled', 'wechat_connect_mp_app_id', 'wechat_connect_mp_app_secret'])
  })
})
