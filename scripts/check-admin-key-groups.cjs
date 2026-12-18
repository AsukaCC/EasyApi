const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, open, request, site } = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,process.argv[2])
    const credentials = {email:'subject@example.test',password:randomUUID()}
    const subject = await server.call('admin/users','POST',credentials)
    const member = (await request(server.base,'/api/v1/auth/login','POST',null,credentials)).access_token
    const key = await request(server.base,'/api/v1/keys','POST',member,{name:'Fixture project'})
    const endpoint = '/api/v1/admin/api-keys/'+key.id
    const groups = []
    for (const name of ['Blue group','Green group']) {
      groups.push(await server.call('admin/groups','POST',{name,platform:'anthropic',subscription_type:'standard',is_exclusive:true,rate_multiplier:1}))
    }
    await request(server.base,endpoint,'PUT',member,{group_ids:[]},403)
    for (const width of [1280,390]) {
      const page = await open(browser,server.base,server.auth,width)
      try {
        await page.goto(server.base+'/admin/users')
        const row = page.locator('.data-table__row:visible, .data-table__mobile-card:visible').filter({hasText:subject.email})
        const trigger = row.locator('.action-menu-trigger')
        await trigger.click({trial:true})
        await trigger.click()
        await page.locator('.action-menu-content').getByRole('button',{name:/API Keys/i}).click()
        const outer = page.getByRole('dialog',{name:/User API Keys/i})
        for (const clear of [false,true]) {
          await outer.getByRole('button',{name:/Manage groups/i}).click()
          const picker = page.getByRole('dialog',{name:/Manage groups/i})
          for (const group of groups) await picker.getByRole('button',{name:new RegExp(group.name)}).click()
          const [response] = await Promise.all([
            page.waitForResponse(r=>new URL(r.url()).pathname===endpoint && r.request().method()==='PUT'),
            picker.getByRole('button',{name:'Save',exact:true}).click()
          ])
          assert.equal(response.status(),200)
          const actual = await request(server.base,'/api/v1/keys/'+key.id,'GET',member)
          assert.deepEqual(actual.group_ids,clear ? null : groups.map(g=>g.id))
        }
        const available = await request(server.base,'/api/v1/groups/available','GET',member)
        assert.ok(groups.every(g=>available.some(row=>row.id===g.id)))
        console.log('PASS '+width+'px: saved ordered groups, cleared binding, retained owner grants')
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
