const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { site, open, docker, request } = require('./local-proxy-site.cjs')

async function inspectStatus(browser, base, auth, width, notice, email, expectedTime) {
  const page = await open(browser, base, auth, width)
  try {
    await page.goto(base + '/admin/announcements')
    const row = page.locator('tr, .data-table__mobile-card').filter({ hasText: notice.title })
    await row.locator('button.views-admin-announcements-view__action').nth(1).click()
    const panel = page.locator('.components-admin-announcements-announcement-read-status-dialog__panel')
    const [reply] = await Promise.all([
      page.waitForResponse(r => {
        const url = new URL(r.url())
        return url.pathname === '/api/v1/admin/announcements/' + notice.id + '/read-status' && url.searchParams.get('search') === email
      }),
      panel.locator('input').fill(email),
    ])
    assert.equal(reply.status(), 200)
    const result = (await reply.json()).data
    assert.equal(result.total, 1)
    if (expectedTime) {
      assert.equal(result.items[0].read_at, expectedTime)
      await panel.getByText(/2025/).first().waitFor()
    } else {
      assert.equal(result.items[0].eligible, true)
      assert.ok(Date.parse(result.items[0].read_at))
    }
    await panel.getByText(email, { exact: true }).waitFor()
    console.log('Administrator searched personal reading status at width', width)
  } finally {
    await page.close()
  }
}

async function main() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    if (process.argv[2] === '--migrated') {
      const { base, token, width, id } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'))
      const user = await request(base, '/api/v1/auth/me', 'GET', token)
      await inspectStatus(browser, base, { user, access_token: token }, width,
        { id, title: 'Migrated notice' }, 'normal@example.test', '2025-01-01T00:00:00.123456Z')
      return
    }
    const server = await site(containers, process.argv[2])
    const credentials = { email: 'reader@example.test', password: randomUUID() }
    await server.call('admin/users', 'POST', credentials)
    const reader = await request(server.base, '/api/v1/auth/login', 'POST', null, credentials)
    const popup = await server.call('admin/announcements', 'POST', {
      title: 'Maintenance', content: 'Read this notice', status: 'active', notify_mode: 'popup',
    })
    for (const [auth, width] of [[server.auth, 1280], [reader, 390]]) {
      const unread = () => request(server.base, '/api/v1/announcements?unread_only=true', 'GET', auth.access_token)
      assert.deepEqual((await unread()).map(item => item.id), [popup.id])
      const page = await open(browser, server.base, auth, width)
      try {
        await page.goto(server.base + '/dashboard')
        const dialog = page.getByRole('dialog', { name: popup.title })
        await dialog.waitFor()
        const [reply] = await Promise.all([
          page.waitForResponse(r => r.request().method() === 'POST' && new URL(r.url()).pathname === '/api/v1/announcements/' + popup.id + '/read'),
          dialog.getByTestId('announcement-popup-dismiss').click(),
        ])
        assert.equal(reply.status(), 200)
        assert.deepEqual(await unread(), [])
        await page.reload()
        const all = await request(server.base, '/api/v1/announcements', 'GET', auth.access_token)
        assert.equal(all[0].id, popup.id)
        assert.ok(Date.parse(all[0].read_at))
        console.log('Read popup and verified personal receipt at width', width)
      } finally {
        await page.close()
      }
    }
    const statusPath = '/api/v1/admin/announcements/' + popup.id + '/read-status'
    await request(server.base, statusPath, 'GET', reader.access_token, undefined, 403)
    for (const width of [1280, 390]) {
      await inspectStatus(browser, server.base, server.auth, width, popup, credentials.email)
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
