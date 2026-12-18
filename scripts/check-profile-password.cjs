const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function verifyForm(browser, server, account, width) {
  const auth = await request(server.base, '/api/v1/auth/login', 'POST', null, account)
  const page = await open(browser, server.base, auth, width)
  const replacement = randomUUID()
  try {
    const [profile] = await Promise.all([
      page.waitForResponse(r => r.request().method() === 'GET' && new URL(r.url()).pathname === '/api/v1/auth/me'),
      page.goto(server.base + '/profile'),
    ])
    assert.equal(profile.status(), 200)
    const {data: owner} = await profile.json()
    assert.equal(owner.id, auth.user.id)
    assert.equal(owner.balance_notify_enabled, true)
    assert.equal(owner.balance_notify_threshold_type, 'fixed')
    assert.equal(owner.balance_notify_threshold, null)
    assert.equal(owner.balance_notify_extra_emails, null)
    const form = page.locator('form').filter({has: page.locator('#old_password')})
    await form.locator('#new_password').fill(replacement)
    await form.locator('#confirm_password').fill(replacement)
    for (const [current, status] of [[randomUUID(), 400], [account.password, 200]]) {
      await form.locator('#old_password').fill(current)
      const [reply] = await Promise.all([
        page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === '/api/v1/user/password'),
        form.getByRole('button').click(),
      ])
      assert.equal(reply.status(), status)
      if (status === 400) assert.equal((await reply.json()).reason, 'PASSWORD_INCORRECT')
    }
    await page.waitForFunction(() => document.querySelector('#old_password')?.value === '')
    await request(server.base, '/api/v1/auth/me', 'GET', auth.access_token, undefined, 401)
    await request(server.base, '/api/v1/auth/login', 'POST', null, account, 401)
    const renewed = await request(server.base, '/api/v1/auth/login', 'POST', null, {email:account.email, password:replacement})
    assert.equal(renewed.user.id, auth.user.id)
    console.log('PASS', width, auth.user.role, 'current password verified, form cleared, old session revoked and new password accepted')
  } finally { await page.close() }
}

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2])
    const member = {email:'member@example.test', password:randomUUID()}
    await server.call('admin/users', 'POST', member)
    await verifyForm(browser, server, member, 390)
    await verifyForm(browser, server, server.admin, 1280)
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
