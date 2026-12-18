const assert = require('node:assert/strict')
const path = require('node:path')
const { chromium } = require('playwright')
const { site, open, docker } = require('./local-proxy-site.cjs')

async function main() {
  const [image, phase = 'after'] = process.argv.slice(2)
  const containers = []
  let browser
  try {
    const { base, auth, call } = await site(containers, image)
    const names = Array.from({ length: 18 }, (_, i) => 'Channel ' + String(i + 1).padStart(2, '0'))
    for (const name of names) await call('admin/channels', 'POST', { name })
    browser = await chromium.launch({ channel: 'chrome' })
    const page = await open(browser, base, auth)
    page.setDefaultTimeout(8000)
    await page.goto(base + '/admin/channels/pricing')
    const table = page.locator('.data-table')
    const rows = table.locator('[data-row-id]')
    await rows.filter({ hasText: names[0] }).waitFor()
    await page.waitForFunction(() => !document.querySelector('.data-table[aria-busy=true]') &&
      document.querySelector('.navigation-progress')?.getBoundingClientRect().height === 0)
    const firstChannel = await rows.filter({ hasText: names[0] }).elementHandle()
    const viewport = table.locator('.data-table__viewport')
    const scrollTop = () => viewport.evaluate(el => el.scrollTop)
    await viewport.evaluate(el => { el.scrollTop = 64 })
    const position = await scrollTop()
    assert.ok(position > 0, 'Fixture table must overflow vertically')
    const order = () => rows.locator('td:first-child').allInnerTexts()
    const header = table.locator('th.is-sortable').first()
    for (const direction of ['asc', 'desc']) {
      const original = await order()
      let release
      const gate = new Promise(resolve => { release = resolve })
      const url = '**/api/v1/admin/channels?**'
      await page.route(url, async route => { await gate; await route.continue() })
      try {
        const [req] = await Promise.all([page.waitForRequest(r => r.url().includes('/api/v1/admin/channels?') &&
          new URL(r.url()).searchParams.get('sort_order') === direction), header.click()])
        assert.equal(new URL(req.url()).searchParams.get('sort_by'), 'name')
        await page.locator('.data-table[aria-busy=true]').waitFor()
        // Give the navigation progress indicator time to pass its display threshold.
        await page.waitForTimeout(250)
        const skeletons = await table.locator('.data-table__refresh-placeholder').count()
        const progress = await page.locator('.navigation-progress').isVisible()
        console.log(direction, { skeletons, progress })
        assert.equal(skeletons > 0, phase === 'before')
        assert.equal(progress, phase === 'before')
        if (direction === 'asc') {
          await page.screenshot({ path: path.join(__dirname, '../docs/evidence/table-sort', phase + '.png') })
        }
        if (phase !== 'before') {
          assert.deepEqual(await order(), original)
          assert.equal(await scrollTop(), position)
          assert.equal(await rows.first().locator('.data-table__cell-content').first().evaluate(
            el => getComputedStyle(el).visibility === 'visible' && getComputedStyle(el).opacity === '1'), true)
        }
      } finally {
        release()
      }
      await page.waitForFunction(() => !document.querySelector('.data-table[aria-busy=true]'))
      await page.unroute(url)
      assert.deepEqual(await order(), direction === 'asc' ? names : [...names].reverse())
      assert.equal(await firstChannel.evaluate((el, name) => el.isConnected && el.textContent.includes(name), names[0]), true)
      if (phase !== 'before') assert.equal(await scrollTop(), position)
      assert.equal(new URL(page.url()).pathname, '/admin/channels/pricing')
    }
  } finally {
    if (browser) await browser.close()
    for (const id of containers) docker('rm', '-fv', id)
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
