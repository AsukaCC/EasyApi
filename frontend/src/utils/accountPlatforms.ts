import type { AccountPlatform } from '@/types'

/**
 * Platforms that can be used by a production account.
 */
export const ACCOUNT_PLATFORMS: readonly AccountPlatform[] = ['openai'] as const

export type AccountPlatformOption = {
  value: AccountPlatform
  label: string
}

export function isAccountPlatform(value: unknown): value is AccountPlatform {
  return typeof value === 'string' && ACCOUNT_PLATFORMS.includes(value as AccountPlatform)
}

export function accountPlatformOptions(t: (key: string) => string): AccountPlatformOption[] {
  return ACCOUNT_PLATFORMS.map((platform) => ({
    value: platform,
    label: t(`admin.accounts.platforms.${platform}`)
  }))
}
