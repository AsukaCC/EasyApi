const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { mkdtemp, rm } = require('node:fs/promises')
const { tmpdir } = require('node:os')
const path = require('node:path')
const { chromium } = require('playwright')
const { site, open, docker, address, request } = require('./local-proxy-site.cjs')

async function main() {
  const directory = await mkdtemp(path.join(tmpdir(), 'easyapi-announcements-'))
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  const route = '/api/v1/admin/announcements'
  try {
    const server = await site(containers, process.argv[2], ['--volume', directory + ':/data'])
    const member = { email: 'member@example.test', password: randomUUID() }
    await server.call('admin/users', 'POST', member)
    docker('stop', server.id)
    execFileSync('sqlite3', [path.join(directory, 'easyapi.sqlite'), `INSERT INTO announcements
      (id,title,content,status,created_at_us,updated_at_us) VALUES
      ('one','Office hours','The **maintenance** window','draft',0,0),
      ('two','Previous notice','An archived announcement','archived',0,0);
      INSERT INTO announcements(id,title,content,status,notify_mode,created_at_us,updated_at_us)
      VALUES ('00000000-0000-4000-8000-000000001280','Banner 1280','Desktop','active','banner',0,0),
      ('00000000-0000-4000-8000-000000000390','Banner 390','Mobile','active','banner',0,0);`])
    docker('start', server.id)
    const base = await address(server.id)
    for (const width of [1280, 390]) {
      const page = await open(browser, base, server.auth, width)
      try {
        const response = (search) => page.waitForResponse(reply => {
          const url = new URL(reply.url())
          return url.pathname === route && url.searchParams.get('search') === search
        })
        const [initial] = await Promise.all([response(null), page.goto(base + '/admin/announcements')])
        assert.equal(initial.status(), 200)
        assert.equal((await initial.json()).data.total, width === 1280 ? 4 : 3)
        const search = page.locator('.views-admin-announcements-view__panel-2 input')
        const [filtered] = await Promise.all([response('maintenance'), search.fill('maintenance')])
        assert.deepEqual((await filtered.json()).data.items.map(item => item.id), ['one'])
        const row = page.locator('tr, .data-table__mobile-card').filter({ hasText: 'Office hours' })
        await row.locator('button.views-admin-announcements-view__action').first().click()
        const preview = page.locator('.announcement-popup__content')
        assert.equal(await preview.locator('strong').innerText(), 'maintenance')
        console.log('PASS Administrator searched and opened Markdown preview at width', width)
        await page.getByTestId('announcement-popup-dismiss').click()
        await preview.waitFor({ state: 'hidden' })
        const title = 'Banner ' + width
        await Promise.all([response(title), search.fill(title)])
        const banner = page.locator('tr, .data-table__mobile-card').filter({ hasText: title })
        const remove = banner.locator('.views-admin-announcements-view__action-3')
        const publicTitles = async () => (await request(base, '/api/v1/announcements/public', 'GET')).map(item => item.title)
        await remove.click()
        await page.locator('.confirm-dialog__button--cancel').click()
        assert((await publicTitles()).includes(title))
        await remove.click()
        const [deleted] = await Promise.all([
          page.waitForResponse(reply => reply.request().method() === 'DELETE' && new URL(reply.url()).pathname.startsWith(route + '/')),
          page.locator('.confirm-dialog__button--danger').click(),
        ])
        assert.equal(deleted.status(), 200)
        await banner.waitFor({state: 'detached'})
        assert.deepEqual(await publicTitles(), width === 1280 ? ['Banner 390'] : [])
        console.log('PASS Administrator cancelled then confirmed deletion at width', width)
      } finally {
        await page.close()
      }
    }
    const login = await request(base, '/api/v1/auth/login', 'POST', null, member)
    await request(base, route, 'GET', login.access_token, undefined, 403)
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
    await rm(directory, { recursive: true, force: true })
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
