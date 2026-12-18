const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, open, docker, request } = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const server = await site(containers, process.argv[2])
    const member = { email: 'dashboard@example.test', password: randomUUID() }
    await server.call('admin/users', 'POST', member)
    const auth = await request(server.base, '/api/v1/auth/login', 'POST', null, member)
    const key = await request(server.base, '/api/v1/keys', 'POST', auth.access_token, { name: 'Dashboard project' })
    const unused = await request(server.base, '/api/v1/keys', 'POST', auth.access_token, { name: 'Unused project' })
    const daily = '/api/v1/user/api-keys/' + key.id + '/usage/daily'
    const details = await request(server.base, daily + '?days=1&timezone=America%2FNew_York', 'GET', auth.access_token)
    assert.deepEqual(details.items, [])
    assert.equal(details.days, 1)
    assert.equal(details.start_date, details.end_date)
    await request(server.base, daily, 'GET', server.auth.access_token, undefined, 403)
    await request(server.base, daily + '?days=91', 'GET', auth.access_token, undefined, 400)
    for (const width of [1280, 390]) {
      const page = await open(browser, server.base, auth, width)
      try {
        const [stats] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/usage/dashboard/stats'),
          page.goto(server.base + '/dashboard'),
        ])
        assert.equal(stats.status(), 200)
        assert.equal((await stats.json()).data.total_api_keys, 2)
        const card = page.locator('.dashboard-key-usage')
        await card.locator('.dashboard-key-usage__key-select').click()
        const [filtered] = await Promise.all([
          page.waitForResponse(r => {
            const url = new URL(r.url())
            return url.pathname === '/api/v1/usage/dashboard/trend' && url.searchParams.get('api_key_id') === key.id
          }),
          page.getByText('Dashboard project', { exact: true }).last().click(),
        ])
        assert.equal(filtered.status(), 200)
        assert.deepEqual((await filtered.json()).data.trend, [])
        assert.equal(await card.locator('.dashboard-key-usage__total strong').first().innerText(), '2')
        console.log('Verified original member dashboard and key selection at width', width)
        const [usage] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/usage/dashboard/api-keys-usage'),
          page.goto(server.base + '/keys'),
        ])
        assert.equal(usage.status(), 200)
        const ids = [key.id, unused.id].sort()
        assert.deepEqual(usage.request().postDataJSON().api_key_ids.sort(), ids)
        const amounts = (await usage.json()).data.stats
        assert.deepEqual(Object.keys(amounts).sort(), ids)
        for (const id of ids) {
          assert.deepEqual(amounts[id], { api_key_id: id, total_requests: 0, total_tokens: 0, today_actual_cost: 0, total_actual_cost: 0 })
        }
        await page.getByText('Unused project', { exact: true }).first().waitFor()
        console.log('Verified original key list batch statistics at width', width)
      } finally {
        await page.close()
      }
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
