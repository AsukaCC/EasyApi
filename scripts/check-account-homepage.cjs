const assert = require('node:assert/strict')
const { createHash, randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, open, request, site } = require('./local-proxy-site.cjs')

async function run() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const server = await site(containers, process.argv[2])
    const name = 'Imported relay'
    const homepage = 'https://relay.example.test'
    const baseUrl = homepage + '/custom/v1/'
    const secret = randomUUID()
    const credentials = { api_key: secret, base_url: baseUrl }
    const configHash = createHash('sha256').update(JSON.stringify({
      Platform: 'openai', Type: 'apikey', Credentials: credentials,
    })).digest('hex')
    const imported = await server.call('admin/accounts/data', 'POST', { data: {
      accounts: [
        { name, type: 'apikey', platform: 'openai', credentials, extra: { upstream_model_catalog: {
          config_hash: configHash, synced_at: '2026-01-03T00:00:00Z', catalog: { models: ['relay-custom-model'] },
        } } },
      ],
      proxies: [],
    } })
    assert.equal(imported.account_created, 1)
    const member = { email: 'member@example.test', password: randomUUID() }
    await server.call('admin/users', 'POST', member)
    const auth = await request(server.base, '/api/v1/auth/login', 'POST', null, member)
    await request(server.base, '/api/v1/admin/accounts', 'GET', auth.access_token, undefined, 403)
    for (const width of [1280, 390]) {
      const mobile = width === 390
      const page = await open(browser, server.base, server.auth, width, mobile)
      try {
        const [response] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/accounts'),
          page.goto(server.base + '/admin/accounts'),
        ])
        assert.equal(response.status(), 200)
        const body = await response.json()
        assert.ok(!JSON.stringify(body).includes(secret))
        assert.equal(body.data.items.find(row => row.name === name).credentials.base_url, baseUrl)
        const link = page.getByRole('link', { name, exact: true })
        await link.waitFor()
        assert.equal(await link.getAttribute('href'), homepage)
        assert.equal(await link.getAttribute('target'), '_blank')
        assert.equal(await link.getAttribute('rel'), 'noopener noreferrer')
        const rows = page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card')
        const activate = control => mobile ? control.tap() : control.click()
        console.log('Verified account homepage at width', width)
        const relay = rows.filter({has:page.getByRole('link',{name,exact:true})})
        const relayMenu = relay.locator('.views-admin-accounts-view__action-9')
        await relayMenu.evaluate(el => el.scrollIntoView({block:'center',behavior:'instant'}))
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
        await activate(relayMenu)
        await activate(page.locator('.action-menu-content').getByRole('button',{name:'Test Connection',exact:true}))
        await page.getByRole('dialog').getByText('relay-custom-model',{exact:true}).waitFor()
        console.log('Verified imported OpenAI catalog in model picker at width', width)
      } finally {
        await page.close()
      }
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
run().catch(error => { console.error(error.message); process.exitCode = 1 })
