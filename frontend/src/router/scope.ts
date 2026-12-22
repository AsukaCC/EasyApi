export function inGatewayScope(path: string): boolean {
  return path !== '/monitor' && !path.startsWith('/monitor/')
}
