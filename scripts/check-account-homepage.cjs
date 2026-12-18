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
        { name: 'Parent', type: 'oauth', platform: 'openai', credentials: {
          access_token: randomUUID(), email: 'parent@example.test', plan_type: 'plus',
          subscription_expires_at: '2030-04-15T12:00:00Z', chatgpt_account_id: 'fixture-id',
        }, extra: { privacy_mode: 'training_off' } },
      ],
      proxies: [],
    } })
    assert.equal(imported.account_created, 2)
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
        const parent = rows.filter({ has: page.getByText('Parent', { exact: true }) })
        const more = parent.locator('.views-admin-accounts-view__action-9')
        await more.evaluate(el => el.scrollIntoView({block:'center',behavior:'instant'}))
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
        const activate = control => mobile ? control.tap() : control.click()
        await activate(more)
        await activate(page.getByRole('button', {name:'Create Spark Shadow',exact:true}))
        const dialog = page.getByRole('dialog')
        const [created] = await Promise.all([
          page.waitForResponse(r => r.request().method() === 'POST' && new URL(r.url()).pathname.endsWith('/shadow')),
          dialog.getByRole('button', {name:'Confirm',exact:true}).click(),
        ])
        assert.equal(created.status(), 200)
        const data = (await created.json()).data
        assert.equal(data.concurrency, 16)
        assert.equal(data.extra.anti_degrade.max_concurrency, 16)
        const child = rows.filter({ has: page.getByText('Parent (Spark)', { exact: true }) })
        const email = child.getByText('parent@example.test', { exact: true })
        await email.waitFor()
        assert.equal(await email.getAttribute('title'), 'parent@example.test · fixture-id')
        assert.match(await child.locator('.account-expiry').innerText(), /2030-04-15/)
        await page.reload()
        const childMenu = child.locator('.views-admin-accounts-view__action-9')
        await childMenu.evaluate(el => el.scrollIntoView({block:'center',behavior:'instant'}))
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
        await activate(childMenu)
        const [catalog] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/accounts/'+data.id+'/models'),
          activate(page.locator('.action-menu-content').getByRole('button',{name:'Test Connection',exact:true})),
        ])
        assert.equal(catalog.status(), 200)
        const models = (await catalog.json()).data
        assert.deepEqual(models.map(m => m.id), ['gpt-5.3-codex-spark'])
        await page.getByRole('dialog').getByText('GPT-5.3 Codex Spark',{exact:true}).waitFor()
        console.log('Verified original Spark test model picker at width', width)
        console.log('Verified account homepage and Spark shadow creation at width', width)
        await server.call('admin/accounts/'+data.id, 'DELETE')
        await page.reload()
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
