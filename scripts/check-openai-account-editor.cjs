// Disposable site only. Do not use or log upstream credentials.
const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { randomUUID } = require('node:crypto')
const { site, open, request, docker } = require('./local-proxy-site.cjs')
const [image, evidence] = process.argv.slice(2)
const containers = []
let step = 'install'
async function run() {
  const { auth, base, call } = await site(containers, image)
  const endpoint = 'https://relay.example.test/custom/v1'
  const alias = 'custom-text'
  const imported = await call('admin/accounts/data', 'POST', { data: { proxies: [], accounts: [{
    platform: 'openai', type: 'apikey', name: 'Local test relay',
    credentials: { api_key: randomUUID(), base_url: endpoint, model_mapping: { [alias]: alias } }
  }] } })
  assert.equal(imported.account_created, 1)
  const member = { email: 'reader@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width, width === 390)
      page.setDefaultTimeout(10000)
      let retired = false
      page.on('request', r => { if (/ollama-cloud-usage|grok-media|antigravity|refresh-tier/.test(r.url())) retired = true })
      step = `open ${width}`
      await page.goto(base + '/admin/accounts')
      await page.locator('.views-admin-accounts-view__action-7:visible').first().click()
      const form = page.locator('#edit-account-form')
      step = `open catalog ${width}`
      await form.locator('.model-whitelist__trigger').click()
      const options = page.getByTestId('select-model')
      await options.first().waitFor()
      const labels = (await options.locator('.model-whitelist__model-name').allTextContents()).map(s => s.trim())
      assert(labels.includes(alias) && labels.includes('gpt-6.2-sol'))
      assert(labels.every(s => /^(gpt-|codex-|custom-text$)/.test(s)))
      if (evidence) await page.locator('.model-whitelist__dropdown').screenshot({ path: `${evidence}-${width}.png`, animations: 'disabled' })
      await form.locator('[data-tour="edit-account-form-name"]').click()
      step = `save ${width}`
      const name = `Local relay ${width}`
      await form.locator('[data-tour="edit-account-form-name"]').fill(name)
      const priority = form.locator('[data-tour="account-form-priority"]')
      assert.equal(await priority.inputValue(), '0')
      const before = process.argv[4] === 'before'
      if (evidence) await priority.locator('..').screenshot({ path: `${evidence}-priority-${width}.png`, animations: 'disabled' })
      if (before) {
        assert(await priority.evaluate(input => input.validity.rangeUnderflow))
        console.log('Reproduced priority 0 rejected', width)
        await page.close()
        continue
      }
      assert.equal(await form.locator(":invalid").count(), 0)
      const [res] = await Promise.all([
        page.waitForResponse(r => r.request().method() === 'PUT' && /\/admin\/accounts\/[^/]+$/.test(r.url())),
        page.locator('button[form="edit-account-form"]').click()
      ])
      assert.equal(res.status(), 200)
      const payload = res.request().postDataJSON()
      assert(!payload.credentials.api_key)
      const saved = (await call('admin/accounts', 'GET')).items[0]
      assert.equal(saved.name, name)
      assert.equal(saved.priority, 0)
      assert.equal(saved.platform, 'openai')
      assert.equal(saved.credentials.base_url, endpoint)
      assert.equal(saved.credentials.model_mapping[alias], alias)
      assert(!retired)
      console.log('PASS catalog, alias and custom endpoint after save', width)
      await page.close()
      step = `permission ${width}`
      const denied = await open(browser, base, login, width, width === 390)
      await denied.goto(base + '/admin/accounts')
      await denied.waitForURL('**/dashboard')
      await request(base, '/api/v1/admin/accounts/' + saved.id, 'PUT', login.access_token, { name: 'denied' }, 403)
      await denied.close()
      console.log('PASS member route and write denied', width)
    }
  } finally { await browser.close() }
}
run().catch(error => {
  console.error('FAIL', step, error.name, error.stack?.split('\n').find(s => s.includes('at run (')))
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
