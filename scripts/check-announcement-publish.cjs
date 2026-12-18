const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { site, open, docker, request } = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const server = await site(containers, process.argv[2])
    for (const width of [1280, 390]) {
      const page = await open(browser, server.base, server.auth, width)
      try {
        const title = 'Maintenance ' + width
        await page.goto(server.base + '/admin/announcements')
        await page.getByRole('button', { name: /Create Announcement|创建公告/ }).filter({ visible: true }).first().click()
        const form = page.locator('#announcement-form')
        await form.locator('input[type=text]').first().fill(title)
        await form.locator('textarea').fill('Scheduled service update')
        const selects = form.locator('.select-trigger')
        await selects.nth(0).click()
        await page.getByRole('option').nth(1).click()
        await selects.nth(1).click()
        await page.getByRole('option').nth(2).click()
        const [reply] = await Promise.all([
          page.waitForResponse(r => r.request().method() === 'POST' && new URL(r.url()).pathname === '/api/v1/admin/announcements'),
          page.locator('button[form="announcement-form"]').click(),
        ])
        assert.equal(reply.status(), 200)
        const item = (await reply.json()).data
        assert.equal(item.notify_mode, 'banner')
        assert.equal(item.status, 'active')
        assert.equal(item.title, title)
        await form.waitFor({ state: 'detached' })
        const banners = await request(server.base, '/api/v1/announcements/public', 'GET')
        assert.equal(banners.find(a => a.id === item.id)?.content, 'Scheduled service update')
        console.log('PASS Published public announcement at width', width)
        const row = page.locator('tr, .data-table__mobile-card').filter({ hasText: title })
        await row.locator('.views-admin-announcements-view__action-2').click()
        const revised = 'Updated service window ' + width
        await form.locator('textarea').fill(revised)
        const [edited] = await Promise.all([
          page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === '/api/v1/admin/announcements/' + item.id),
          page.locator('button[form="announcement-form"]').click(),
        ])
        assert.equal(edited.status(), 200)
        assert.deepEqual(edited.request().postDataJSON(), { content: revised })
        await form.waitFor({ state: 'detached' })
        const saved = await request(server.base, '/api/v1/announcements/public', 'GET')
        assert.equal(saved.find(a => a.id === item.id)?.content, revised)
        console.log('PASS Edited public announcement at width', width)
      } finally {
        await page.close()
      }
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
