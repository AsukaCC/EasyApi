const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { site, open, docker, request } = require('./local-proxy-site.cjs')

async function main() {
  const [image, mode = 'after'] = process.argv.slice(2)
  const containers = []
  let browser
  try {
    const { base, auth, call } = await site(containers, image, ['--volume', '/data', '-e', 'OPS_ENABLED=true'])
    await call('admin/settings', 'PUT', { ops_monitoring_enabled: true })
    browser = await chromium.launch({ channel: 'chrome' })
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      page.setDefaultTimeout(12000)
      const capture = name => page.screenshot({ path: `.cache/settings-${mode}-${name}-${width}.png` })
      await page.goto(base + '/admin/orders/settings')
      await page.locator('.settings-page-form').waitFor()
      await capture('payment')
      if (mode !== 'before') {
        const buttons = page.locator('.settings-directory__topics button')
        for (const [path, count] of [['platform', 2], ['compliance', 2], ['access', 4], ['gateway', 4], ['operations', 3], ['payment', 4]]) {
          await page.goto(base + (path === 'payment' ? '/admin/orders/settings' : '/admin/settings/' + path))
          await buttons.first().waitFor()
          assert.equal(await buttons.count(), count)
          for (const button of await buttons.all()) {
            await button.click()
            assert.equal(await button.getAttribute('aria-pressed'), 'true')
          }
        }
        await buttons.nth(1).click()
        const amount = page.locator('.settings-page-form input[type=number]:visible').first()
        await amount.fill('19')
        await buttons.nth(0).click()
        assert.equal(await amount.count(), 0)
        await buttons.nth(1).click()
        assert.equal(await amount.inputValue(), '19')
        console.log('PASS six settings sections and payment draft', width)
      }
      await page.goto(base + '/admin/ops/settings')
      const interval = page.locator('.ops-feature-settings input[type=number]').first()
      await interval.waitFor()
      await capture('collection')
      if (mode !== 'before') {
        await interval.fill('13')
        await page.locator('.ops-feature-settings__actions .btn-primary').click()
        assert.equal(await interval.evaluate(el => el.validity.rangeUnderflow), true)
        await page.getByText('Metrics collection interval must be an integer from 60 to 3600 seconds').first().waitFor()
        await interval.fill('93')
        await Promise.all([page.waitForResponse(r => r.url().endsWith('/admin/settings') && r.request().method() === 'PUT' && r.ok()), page.locator('.ops-feature-settings__actions .btn-primary').click()])
        await page.reload()
        await interval.waitFor()
        assert.equal(await interval.inputValue(), '93')
        const nav = page.locator('.ops-feature-settings__nav button')
        await nav.nth(1).click()
        await page.locator('.views-admin-ops-components-ops-runtime-settings-card__heading').waitFor()
        await nav.nth(2).click()
        const policy = page.locator('.ops-policy-nav button')
        await policy.first().waitFor()
        for (const button of await policy.all()) {
          await button.click()
          assert.equal(await button.getAttribute('aria-pressed'), 'true')
        }
        console.log('PASS collection save, runtime and four policy sections', width)
      }
      await page.goto(base + '/admin/ops')
      await page.locator('.views-admin-ops-components-ops-dashboard-header__panel').waitFor()
      if (mode !== 'before') {
        const expand = page.locator('.ops-summary__toggle')
        await expand.waitFor()
        assert.equal(await page.locator('.ops-summary__metrics dt').count(), 4)
        await expand.click()
        await page.locator('[data-testid=output-tps-card]').waitFor()
        await expand.click()
        assert.equal(await page.locator('[data-testid=output-tps-card]').count(), 0)
        console.log('PASS monitoring metrics and disclosure', width)
      }
      await capture('ops')
      await page.close()
    }
    if (mode !== 'before') {
      const member = { email: 'member@example.test', password: require('node:crypto').randomUUID() }
      await call('admin/users', 'POST', member)
      const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
      const page = await open(browser, base, login)
      for (const route of ['/admin/ops', '/admin/ops/settings', '/admin/orders/settings']) {
        await page.goto(base + route)
        await page.waitForURL('**/dashboard')
      }
      await request(base, '/api/v1/admin/settings', 'GET', login.access_token, undefined, 403)
      await page.close()
      console.log('PASS member access restrictions')
    }
  } finally {
    if (browser) await browser.close()
    for (const id of containers) docker('rm', '-fv', id)
  }
}

main().catch(error => { console.error(error.message); process.exitCode = 1 })
