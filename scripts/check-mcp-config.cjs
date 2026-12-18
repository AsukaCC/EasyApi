const assert = require('node:assert/strict')
const {chromium} = require('playwright')
const {site, open, docker} = require('./local-proxy-site.cjs')

async function checkDiscovery(base, enabled) {
  const metadata = await fetch(base + '/.well-known/oauth-authorization-server')
  assert.equal(metadata.status, enabled ? 200 : 503)
  assert.equal(metadata.headers.get('access-control-allow-origin'), '*')
  const issuer = 'https://mcp.example.test:443'
  if (enabled) {
    assert.deepEqual(await metadata.json(), {
      issuer, authorization_endpoint: 'https://web.example.test/panel/oauth/mcp/authorize',
      token_endpoint: issuer + '/api/v1/mcp/oauth/token', registration_endpoint: issuer + '/api/v1/mcp/oauth/register',
      revocation_endpoint: issuer + '/api/v1/mcp/oauth/revoke', response_types_supported: ['code'],
      grant_types_supported: ['authorization_code', 'refresh_token'], code_challenge_methods_supported: ['S256'],
      token_endpoint_auth_methods_supported: ['none'], revocation_endpoint_auth_methods_supported: ['none'], scopes_supported: ['mcp'],
    })
  } else {
    assert.equal((await metadata.json()).error, 'server_error')
  }
  for (const suffix of ['', '/api/v1/mcp']) {
    const url = base + '/.well-known/oauth-protected-resource' + suffix
    const headers = { Origin: 'https://client.example.test', 'X-Forwarded-Host': 'proxy.example.test' }
    const reply = await fetch(url, {headers})
    assert.equal(reply.status, enabled ? 200 : 503)
    assert.equal(reply.headers.get('access-control-allow-origin'), '*')
    assert.equal(reply.headers.get('access-control-allow-credentials'), null)
    const body = await reply.json()
    if (enabled) {
      assert.deepEqual(body, {
        resource: 'https://mcp.example.test:443/api/v1/mcp',
        authorization_servers: ['https://mcp.example.test:443'],
        scopes_supported: ['mcp'], bearer_methods_supported: ['header'],
        resource_name: 'Sub2API management',
      })
    } else {
      assert.deepEqual(body, {error: 'server_error', error_description: 'MCP is disabled; set MCP_PUBLIC_URL to enable it'})
      assert.equal(reply.headers.get('cache-control'), 'no-store')
      assert.equal(reply.headers.get('pragma'), 'no-cache')
    }
    for (const method of ['GET', 'POST']) {
      const preflight = await fetch(url, {method: 'OPTIONS', headers: {...headers, 'Access-Control-Request-Method': method}})
      assert.equal(preflight.status, method === 'GET' ? 204 : 403)
    }
  }
  console.log('PASS protected resource discovery and preflight', enabled ? 'enabled' : 'disabled')
}

async function checkPage(browser, server, enabled, width) {
  const page = await open(browser, server.base, server.auth, width)
  const response = () => page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/user/mcp/config')
  try {
    const [result] = await Promise.all([response(), page.goto(server.base + '/settings/mcp')])
    assert.equal(result.status(), enabled ? 200 : 503)
    assert.equal(result.headers()['cache-control'], 'no-store')
    assert.equal(result.headers().pragma, 'no-cache')
    const endpoint = page.locator('#mcp-endpoint')
    const copy = page.getByTestId('copy-endpoint')
    if (enabled) {
      const expected = 'https://mcp.example.test:443/api/v1/mcp'
      await page.waitForFunction(value => document.querySelector('#mcp-endpoint')?.value === value, expected)
      await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], {origin: server.base})
      await copy.click()
      assert.equal(await page.evaluate(() => navigator.clipboard.readText()), expected)
    } else {
      const [retry] = await Promise.all([response(), page.getByTestId('retry-connection').click()])
      assert.equal(retry.status(), 503)
      assert.equal(await copy.isDisabled(), true)
      assert.equal(await endpoint.inputValue(), '')
    }
    console.log('PASS', width, enabled ? 'configured endpoint copied' : 'disabled endpoint retried')
  } finally {
    await page.close()
  }
}

async function checkSavedFrontend(browser, server, width) {
  const saved = 'https://saved.example.test/site-' + width
  await server.call('admin/settings', 'PUT', {frontend_url: saved})
  const metadata = () => fetch(server.base + '/.well-known/oauth-authorization-server').then(r => r.json())
  assert.equal((await metadata()).authorization_endpoint, saved + '/oauth/mcp/authorize')
  const page = await open(browser, server.base, server.auth, width)
  try {
    await page.goto(server.base + '/admin/settings/access')
    for (const name of ['Email Verification', 'Password Reset']) {
      const toggle = page.getByText(name, {exact:true}).and(page.locator('label'))
      const control = toggle.locator('../..').getByRole('switch')
      if (!(await control.isChecked())) await control.click()
    }
    const field = page.locator('label').filter({hasText: /^Frontend URL$/}).locator('..').locator('input')
    assert.equal(await field.inputValue(), saved)
  } finally {
    await page.close()
  }
  await server.call('admin/settings', 'PUT', {frontend_url: null})
  assert.equal((await metadata()).authorization_endpoint, 'https://web.example.test/panel/oauth/mcp/authorize')
  console.log('PASS', width, 'admin API update, original settings field, metadata override and explicit clear')
}

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN})
  try {
    for (const enabled of [false, true]) {
      const args = ['--volume', '/data']
      if (enabled) args.push('--env', 'MCP_PUBLIC_URL= HTTPS://MCP.Example.TEST:443/api/v1/mcp ')
      if (enabled) args.push('--env', 'SERVER_FRONTEND_URL=https://web.example.test/panel/')
      const server = await site(containers, process.argv[2], args)
      await checkDiscovery(server.base, enabled)
      for (const width of [1280, 390]) await checkPage(browser, server, enabled, width)
      if (enabled) for (const width of [1280, 390]) await checkSavedFrontend(browser, server, width)
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}

main().catch(error => { console.error(error.message); process.exitCode = 1 })
