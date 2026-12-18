// Retired endpoints stay unavailable even when older databases enable their flags.
const retired = [
  '/affiliate', '/admin/affiliates', '/tickets', '/admin/tickets',
  '/settings/mcp', '/oauth/mcp', '/admin/announcements', '/monitor',
  '/admin/channels/monitor', '/model-plaza', '/admin/model-plaza',
  '/custom', '/available-channels', '/admin/settings/features',
  '/admin/settings/updates', '/usage-guide', '/admin/usage-guide',
]

export function inGatewayScope(path: string): boolean {
  return !retired.some((prefix) => path === prefix || path.startsWith(prefix + '/'))
}
