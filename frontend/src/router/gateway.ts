// Menu, simple-mode guard, prefetch and legacy links share canonical paths.
export const gatewayPaths = {
  policy: '/admin/gateway',
  models: '/admin/gateway/models',
  upstream: '/admin/gateway/upstream',
  rules: '/admin/gateway/rules',
  traffic: '/admin/gateway/traffic',
} as const

export const gatewayAliases = [
  ['/admin/settings/gateway', gatewayPaths.policy],
  ['/settings/upstream', gatewayPaths.upstream],
  ['/admin/platform-gateway', gatewayPaths.upstream],
  ['/admin/gateway-traffic', gatewayPaths.traffic],
  ['/admin/ops', gatewayPaths.traffic],
  ['/admin/channel', gatewayPaths.traffic],
  ['/admin/channels', gatewayPaths.traffic],
  ['/admin/channels/pricing', gatewayPaths.models],
  ['/admin/channels/monitor', gatewayPaths.traffic],
  ['/admin/channels/monitor/settings', gatewayPaths.traffic],
  ['/admin/settings/features/channel-monitor', gatewayPaths.traffic],
] as const

export function requestRecordQuery(scope: 'all' | 'regular' | 'admin' | 'system' = 'all') {
  return { tab: 'analysis', view: 'records', scope } as const
}

export const requestRecordAliases = [
  ['/admin/usage', 'all'],
  ['/admin/usage/users', 'regular'],
  ['/admin/usage/admin', 'admin'],
  ['/admin/accounts/usage', 'regular'],
  ['/admin/accounts/admin-usage', 'admin'],
] as const
