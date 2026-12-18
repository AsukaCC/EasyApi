const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { mkdtemp, rm } = require('node:fs/promises')
const { tmpdir } = require('node:os')
const path = require('node:path')
const { chromium } = require('playwright')
const { site, docker, address } = require('./local-proxy-site.cjs')

async function main() {
  const directory = await mkdtemp(path.join(tmpdir(), 'easyapi-banners-'))
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const server = await site(containers, process.argv[2], ['--volume', directory + ':/data'])
    docker('stop', server.id)
    execFileSync('sqlite3', [path.join(directory, 'easyapi.sqlite'), `INSERT INTO announcements
      (id,title,content,status,notify_mode,targeting,created_at_us,updated_at_us) VALUES
      ('one','Scheduled maintenance','**Today** at noon','active','banner',NULL,0,0),
      ('two','Members only','Private','active','banner','{"any_of":[{"all_of":[]}]}',0,0);`])
    docker('start', server.id)
    const base = await address(server.id)
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 860 }, serviceWorkers: 'block' })
      try {
        await page.route('**/*', route => new URL(route.request().url()).origin === base ? route.continue() : route.abort())
        const response = () => page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/announcements/public')
        const [reply] = await Promise.all([response(), page.goto(base + '/login')])
        assert.equal(reply.status(), 200)
        assert.deepEqual((await reply.json()).data.map(a => a.id), ['one'])
        const card = page.locator('.announcement-float__card')
        assert.equal(await card.locator('h3').innerText(), 'Scheduled maintenance')
        assert.equal(await card.locator('p').innerText(), 'Today at noon')
        await card.getByRole('button').click()
        await card.waitFor({ state: 'detached' })
        const [reloaded] = await Promise.all([response(), page.reload()])
        assert.deepEqual((await reloaded.json()).data.map(a => a.id), ['one'])
        assert.deepEqual(await page.evaluate(() => JSON.parse(sessionStorage.getItem('announcement_banner_dismissed'))), ['one'])
        assert.equal(await card.count(), 0)
        console.log('Anonymous banner shown and dismissed across reload at width', width)
      } finally {
        await page.close()
      }
    }
  } finally {
    await browser.close()
    for (const id of containers) docker('rm', '-f', '-v', id)
    await rm(directory, { recursive: true, force: true })
  }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
