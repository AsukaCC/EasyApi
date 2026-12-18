const assert = require('node:assert/strict')
const {execFileSync} = require('node:child_process')
const {randomUUID} = require('node:crypto')
const {mkdtemp,rm} = require('node:fs/promises')
const {tmpdir} = require('node:os')
const path = require('node:path')
const {chromium} = require('playwright')
const {site,open,docker,address,request} = require('./local-proxy-site.cjs')

async function main() {
  const directory = await mkdtemp(path.join(tmpdir(),'easyapi-offers-'))
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,process.argv[2],['--volume',directory+':/data'])
    const member = {email:'member@example.test',password:randomUUID()}
    await server.call('admin/users','POST',member)
    docker('stop',server.id)
    execFileSync('sqlite3',[path.join(directory,'easyapi.sqlite'),`BEGIN;
      UPDATE groups SET name='Example group',config=json_set(config,'$.dynamic_rate_rules',
        json('[{"id":"event","name":"Example","start_at":"2020-01-01T00:00:00Z","end_at":"2099-01-01T00:00:00Z","enabled":true,"activation_spend":1,"discount_coefficient":0.8}]'));
      INSERT INTO usage_cost_events SELECT 'fixture',id,(unixepoch()-5)*1000000,'1' FROM users WHERE role='admin';
      COMMIT;`])
    docker('start',server.id)
    const base = await address(server.id)
    for (const [account,width,status] of [[server.admin,1280,'participating'],[member,390,'below_threshold']]) {
      const auth = await request(base,'/api/v1/auth/login','POST',null,account)
      const page = await open(browser,base,auth,width)
      try {
        const [reply] = await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/dynamic-rate-offers'),
          page.goto(base+'/dashboard'),
        ])
        assert.equal(reply.status(),200)
        const offers = (await reply.json()).data
        assert.equal(offers.length,1)
        assert.equal(offers[0].status,status)
        const card = page.locator('.dashboard-dynamic-rate-offer__item')
        assert.equal(await card.locator('strong').innerText(),'Example group')
        assert((await card.locator('.dashboard-dynamic-rate-offer__discount').innerText()).includes('20'))
        assert.equal(await card.locator('.dashboard-dynamic-rate-offer__status--active').count(),Number(status==='participating'))
        if (status==='below_threshold') assert((await card.locator('.dashboard-dynamic-rate-offer__participation').innerText()).includes('0'))
        console.log('PASS',width,'original dashboard offer',status)
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    await rm(directory,{recursive:true,force:true})
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
