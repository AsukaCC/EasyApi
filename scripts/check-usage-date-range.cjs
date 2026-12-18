const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const { site, open, docker } = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const server = await site(containers, process.argv[2])
    for (const width of [1280, 390]) {
      const page = await open(browser, server.base, server.auth, width)
      try {
        await page.goto(server.base + '/usage')
        const trigger = page.locator('.date-range-picker__trigger').first()
        const panel = page.locator('.date-range-dropdown')
        const inputs = panel.locator('input[type=text]')
        const dates = () => inputs.evaluateAll(nodes => nodes.map(n => n.value))
        await trigger.click()
        const original = await dates()
        const preset = panel.locator('.date-range-dropdown__preset').filter({hasText: /Last 7 Days|最近7天|近 7 天/i})
        await preset.click()
        const selected = await dates()
        assert.equal(selected.length, 2)
        assert.notDeepEqual(selected, original)
        await page.keyboard.press('Escape')
        await trigger.click()
        assert.deepEqual(await dates(), original)
        await preset.click()
        const [reply] = await Promise.all([
          page.waitForResponse(r => {
            const url = new URL(r.url())
            return url.pathname === '/api/v1/usage' && url.searchParams.get('start_date') === selected[0]
              && url.searchParams.get('end_date') === selected[1]
          }),
          panel.locator('.date-range-dropdown__apply').click(),
        ])
        assert.equal(reply.status(), 200)
        await trigger.click()
        assert.deepEqual(await dates(), selected)
        console.log('Cancelled and applied the usage date range at width', width)
      } finally {
        await page.close()
      }
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
