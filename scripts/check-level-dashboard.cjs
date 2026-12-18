const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {site, open, docker, request} = require('./local-proxy-site.cjs')

async function main() {
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  const containers = []
  try {
    const server = await site(containers,process.argv[2])
    const member = {email:'member@example.test',password:randomUUID()}
    await server.call('admin/users','POST',member)
    for (const [account,width] of [[server.admin,1280],[member,390]]) {
      const auth = await request(server.base,'/api/v1/auth/login','POST',null,account)
      const page = await open(browser,server.base,auth,width)
      try {
        const [response] = await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/level'),
          page.goto(server.base+'/dashboard'),
        ])
        assert.equal(response.status(),200)
        const profile = (await response.json()).data
        assert.equal(profile.user_id,auth.user.id)
        assert.equal(profile.configured,true)
        const tier = profile.rules[0].current_tier_name
        const card = page.locator('.dashboard-level')
        assert.equal(await card.locator('.dashboard-level__badge').innerText(),tier)
        await card.locator('.dashboard-level__view-full').click()
        const dialog = page.getByRole('dialog')
        assert.equal(await dialog.locator('.dashboard-level__level').innerText(),tier)
        assert.equal(await dialog.locator('.dashboard-level__tier-name').count(),profile.rules[0].tiers.length)
        console.log('PASS',width,'owner dashboard, current tier and full progress')
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
