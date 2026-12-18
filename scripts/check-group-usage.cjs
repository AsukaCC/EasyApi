const assert = require('node:assert/strict')
const { readFileSync } = require('node:fs')
const { chromium } = require('playwright')

async function run({ base, user, token, gid }) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport:{width,height:844}, hasTouch:width===390, locale:'zh-CN', serviceWorkers:'block'})
      await page.route('**/*', route => new URL(route.request().url()).origin===base ? route.continue() : route.abort())
      await page.goto(base+'/login')
      await page.evaluate(({ user, token }) => {
        localStorage.setItem('auth_user',JSON.stringify(user))
        localStorage.setItem('auth_token',token)
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true')
      },{user,token})
      const [response, capacity] = await Promise.all([
        page.waitForResponse(r => new URL(r.url()).pathname==='/api/v1/admin/groups/usage-summary'),
        page.waitForResponse(r => new URL(r.url()).pathname==='/api/v1/admin/groups/capacity-summary'),
        page.goto(base+'/admin/groups'),
      ])
      assert.equal(response.status(),200)
      assert.equal(capacity.status(),200)
      assert.deepEqual((await capacity.json()).data,[{group_id:gid,concurrency_used:0,concurrency_max:7,
        sessions_used:0,sessions_max:3,rpm_used:0,rpm_max:23}])
      const badge=page.locator('.components-common-group-capacity-badge__panel:visible')
      await badge.waitFor()
      assert.deepEqual(await badge.locator('.components-common-group-capacity-badge__text').allTextContents(),['0','7','0','3','0','23'])
      console.log(`PASS: ${width}px group capacity displays concurrency, sessions and RPM`)
      assert.deepEqual((await response.json()).data,[{group_id:gid,today_cost:1.25,yesterday_cost:2.5,total_cost:7.75}])
      const values = page.locator('.views-admin-groups-view__panel-12:visible > .views-admin-groups-view__text-10 > .views-admin-groups-view__text-14')
      await values.first().waitFor()
      assert.deepEqual((await values.allTextContents()).map(v => v.trim().split(' ')[0]),['1.25','2.50','7.75'])
      console.log(`PASS: ${width}px group usage displays today, yesterday and total paid cost`)
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

run(JSON.parse(readFileSync(0,'utf8'))).catch(error => { console.error(error.message); process.exitCode=1 })
