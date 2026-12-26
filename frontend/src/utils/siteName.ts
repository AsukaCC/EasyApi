/** Match the default workspace branding without changing the stored site settings. */
export function siteDisplayName(name?: string | null): string {
  const customName = name?.trim()
  return customName && customName !== 'EasySub2api' ? customName : 'EasyApi'
}
