const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function verify(browser, server, auth, width, enabled) {
  const page = await open(browser, server.base, auth, width)
  try {
    await page.goto(server.base + '/profile')
    await page.locator('#old_password').waitFor()
    const threshold = page.locator('input[type="number"].components-user-profile-profile-balance-notify-card__field-2')
    if (enabled) {
      await threshold.waitFor()
      assert.match(await threshold.getAttribute('placeholder'), /17/)
      const save = page.locator('.components-user-profile-profile-balance-notify-card__panel-5').filter({has:threshold}).getByRole('button')
      const toggle = page.locator('label.components-user-profile-profile-balance-notify-card__label-2')
      const submit = async control => {
        const [response] = await Promise.all([
          page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === '/api/v1/user'),
          control.click(),
        ])
        assert.equal(response.status(), 200)
        return (await response.json()).data
      }
      await threshold.fill('23.45')
      assert.equal((await submit(save)).balance_notify_threshold, 23.45)
      await page.reload()
      await page.waitForFunction(() => document.querySelector('input.components-user-profile-profile-balance-notify-card__field-2[type="number"]')?.value === '23.45')
      await threshold.fill('')
      assert.equal((await submit(save)).balance_notify_threshold, null)
      assert.equal((await submit(toggle)).balance_notify_enabled, false)
      await page.reload()
      await toggle.waitFor()
      await threshold.waitFor({state:'hidden'})
      assert.equal((await submit(toggle)).balance_notify_enabled, true)
      await threshold.waitFor()
      assert.equal(await threshold.inputValue(), '')
    } else {
      assert.equal(await page.locator('.components-user-profile-profile-balance-notify-card__heading').count(), 0)
    }
  } finally {
    await page.close()
  }
}

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2])
    const account = {email:'member@example.test', password:randomUUID()}
    await server.call('admin/users', 'POST', account)
    const member = await request(server.base, '/api/v1/auth/login', 'POST', null, account)
    for (const enabled of [true,false]) {
      const settings = {balance_low_notify_enabled:enabled, balance_low_notify_threshold:17}
      await server.call('admin/settings', 'PUT', settings)
      const publicSettings = await request(server.base, '/api/v1/settings/public', 'GET')
      assert.equal(publicSettings.balance_low_notify_enabled, enabled)
      await verify(browser, server, member, 390, enabled)
      await verify(browser, server, server.auth, 1280, enabled)
    }
    console.log('PASS: original profile card and system default threshold, enabled and disabled at 390px and 1280px')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
