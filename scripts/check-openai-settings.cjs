// Verify the real save payloads on a disposable installation with no upstream credentials.
const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { randomUUID } = require('node:crypto')
const { site, open, request, docker } = require('./local-proxy-site.cjs')
const containers = []
const [image, mode = 'after', evidence] = process.argv.slice(2)
async function save(page) {
  const [res] = await Promise.all([
    page.waitForResponse(r => r.url().endsWith('/admin/settings') && r.request().method() === 'PUT'),
    page.locator('.settings-save-bar__button').click()
  ])
  if (res.status() !== 200) {
    const code = await res.json().then(body => body.code).catch(() => undefined)
    throw Error(`settings status ${res.status()} code ${typeof code === 'number' ? code : 'unknown'}`)
  }
  return res.request().postDataJSON()
}
async function run() {
  const { auth, base, call } = await site(containers, image)
  const member = { email: 'reader@example.test', password: randomUUID() }
  await call('admin/users', 'POST', member)
  const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
  const browser = await chromium.launch({ channel: 'chrome' })
  try {
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      page.setDefaultTimeout(15000)
      let retired = false
      page.on('request', r => { if (r.url().includes('/ollama-cloud-usage/')) retired = true })
      await page.goto(base + '/admin/settings/gateway')
      const input = page.getByTestId('account-scheduling-threshold-openai')
      await input.waitFor()
      if (evidence) await page.locator('.views-admin-settings-view__panel-84').screenshot({ path: `${evidence}-${width}.png`, animations: 'disabled' })
      if (mode === 'before') { await page.close(); continue }
      assert.equal(await page.locator('[data-testid^=account-scheduling-threshold-]').count(), 1)
      assert.equal(await page.getByTestId('ollama-cloud-usage-global-settings').count(), 0)
      const threshold = width === 1280 ? 81 : 74
      await input.fill(String(threshold))
      const gateway = await save(page)
      assert.deepEqual(gateway.account_scheduling_thresholds, { openai: threshold })
      assert(!Object.keys(gateway).some(k => k.startsWith('grok_')))
      await page.reload()
      assert.equal(await input.inputValue(), String(threshold))
      console.log('PASS gateway save and reload', width)
      await page.goto(base + '/admin/settings/access')
      const defaults = page.locator('.settings-directory__topics button').nth(2)
      await defaults.click()
      const daily = page.locator('tr:visible').filter({ hasText: 'openai' }).locator('input[type=number]').first()
      const limit = width === 1280 ? '15' : '25'
      await daily.fill(limit)
      const access = await save(page)
      assert(!('account_scheduling_thresholds' in access))
      assert.equal(access.default_platform_quotas.openai.daily, Number(limit))
      const maps = Object.keys(access).filter(k => k.endsWith('_platform_quotas'))
      assert(maps.length > 1)
      for (const k of maps) assert.deepEqual(Object.keys(access[k]), ['openai'])
      await page.reload()
      await defaults.click()
      assert.equal(await daily.inputValue(), limit)
      const settings = await call('admin/settings', 'GET')
      assert(!Object.keys(settings).some(k => k.startsWith('grok_')))
      for (const k of maps) assert.deepEqual(Object.keys(settings[k]), ['openai'])
      await request(base, '/api/v1/admin/settings', 'PUT', auth.access_token, {
        grok_default_text_model: 'retired', account_scheduling_thresholds: { openai: 45 }
      }, 400)
      await request(base, '/api/v1/admin/settings', 'PUT', auth.access_token, {
        default_platform_quotas: { openai: { daily: 47 }, grok: { weekly: 10 } }
      }, 400)
      const readThresholds = async () => (await call('admin/settings', 'GET')).account_scheduling_thresholds
      assert.equal((await call('admin/settings', 'GET')).default_platform_quotas.openai.daily, Number(limit))
      assert.deepEqual(await readThresholds(), { openai: threshold })
      await request(base, '/api/v1/admin/settings', 'PUT', auth.access_token, { account_scheduling_thresholds: { openai: 90, grok: 80 } }, 400)
      assert.deepEqual(await readThresholds(), { openai: threshold })
      assert(!retired)
      console.log('PASS default quotas, isolated fields and reload', width)
      await page.close()
      const restricted = await open(browser, base, login, width)
      for (const tab of ['gateway', 'access']) {
        await restricted.goto(base + '/admin/settings/' + tab)
        await restricted.waitForURL('**/dashboard', { timeout: 10000 })
      }
      await request(base, '/api/v1/admin/settings', 'PUT', login.access_token, { account_scheduling_thresholds: { openai: 42 } }, 403)
      await restricted.close()
      console.log('PASS member denied', width)
    }
  } finally { await browser.close() }
}
run().catch(e => {
  console.error('FAIL', e.name, e.message.startsWith('settings status') ? e.message : '', e.stack.split('\n').filter(line => line.includes('check-openai-settings.cjs:')).join(' '))
  process.exitCode = 1
}).finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
