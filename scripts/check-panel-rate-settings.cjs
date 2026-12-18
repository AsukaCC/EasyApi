const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { randomUUID } = require('node:crypto')
const { site, open, docker, address, request } = require('./local-proxy-site.cjs')

async function inspectMigrated(browser, { base, token, width, expected }) {
  const user = await request(base, '/api/v1/auth/me', 'GET', token)
  const page = await open(browser, base, { user, access_token: token }, width)
  try {
    const loaded = page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/settings/panel-rate-limit')
    await page.goto(base + '/admin/settings/access')
    assert.deepEqual((await (await loaded).json()).data, expected)
    const card = page.locator('.card').filter({ has: page.getByTestId('panel-rate-limit-save') })
    const toggle = card.getByRole('switch').first()
    await card.locator('[role=switch][aria-checked=false]').first().waitFor()
    assert.equal(await toggle.getAttribute('aria-checked'), 'false')
    await toggle.click()
    const values = await card.locator('input[type=number]').evaluateAll(inputs => inputs.map(input => Number(input.value)))
    assert.deepEqual(values, [expected.user_rpm, expected.heavy_rpm, expected.public_ip_rpm])
    assert.equal(await card.getByRole('switch').last().getAttribute('aria-checked'), String(expected.exempt_admin))
    console.log('Verified migrated panel limits in original settings page at width', width)
  } finally {
    await page.close()
  }
}

async function main() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    if (process.argv[2] === '--migrated') {
      await inspectMigrated(browser, JSON.parse(require('node:fs').readFileSync(0, 'utf8')))
      return
    }
    const server = await site(containers, process.argv[2])
    const route = 'admin/settings/panel-rate-limit'
    let previous = 300
    for (const [width, rpm] of [[1280, 11], [390, 7]]) {
      const page = await open(browser, server.base, server.auth, width)
      try {
        const loaded = page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/' + route)
        await page.goto(server.base + '/admin/settings/access')
        assert.equal((await (await loaded).json()).data.public_ip_rpm, previous)
        const card = page.locator('.card').filter({ has: page.getByTestId('panel-rate-limit-save') })
        const input = card.locator('input[type=number]').nth(2)
        await page.waitForFunction(expected => {
          const card = document.querySelector('[data-testid="panel-rate-limit-save"]')?.closest('.card')
          return card?.querySelectorAll('input[type=number]')[2]?.value === String(expected)
        }, previous)
        await input.fill(String(rpm))
        await card.getByTestId('panel-rate-limit-user-rpm').fill('3')
        await card.locator('input[type=number]').nth(1).fill('1')
        const [response] = await Promise.all([
          page.waitForResponse(r => r.url().endsWith('/' + route) && r.request().method() === 'PUT'),
          card.getByTestId('panel-rate-limit-save').click(),
        ])
        assert.equal(response.status(), 200)
        assert.equal((await response.json()).data.public_ip_rpm, rpm)
        previous = rpm
        console.log('Saved public IP limit through original settings page at width', width)
      } finally {
        await page.close()
      }
      const credentials = { email: 'member' + width + '@example.test', password: randomUUID() }
      await server.call('admin/users', 'POST', credentials)
      const login = () => request(server.base, '/api/v1/auth/login', 'POST', null, credentials)
      const first = await login()
      const second = await login()
      await request(server.base, '/api/v1/usage', 'GET', first.access_token)
      await request(server.base, '/api/v1/usage/stats', 'GET', second.access_token, undefined, 429)
      await request(server.base, '/api/v1/user/profile', 'GET', first.access_token)
      await request(server.base, '/api/v1/auth/me', 'GET', second.access_token, undefined, 429)
      console.log('Verified shared user and heavy limits across two sessions at width', width)
    }
    docker('restart', server.id)
    const base = await address(server.id)
    assert.equal((await request(base, '/api/v1/' + route, 'GET', server.auth.access_token)).public_ip_rpm, previous)
    console.log('Verified saved threshold after Docker restart')
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
