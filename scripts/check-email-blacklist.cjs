const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker,open,request,site} = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,process.argv[2])
    for (const width of [1280,390]) {
      const credentials = {email:'demo.'+width+'+member@googlemail.com',password:randomUUID()}
      await server.call('admin/users','POST',credentials)
      const member = await request(server.base,'/api/v1/auth/login','POST',null,credentials)
      const page = await open(browser,server.base,server.auth,width)
      try {
        await page.goto(server.base+'/admin/settings/access')
        await page.getByTestId('email-blacklist-edit').click()
        await page.getByTestId('email-blacklist-bulk-input').fill('demo'+width+'@gmail.com')
        await page.getByTestId('email-blacklist-bulk-add').click()
        await page.getByTestId('email-blacklist-save').click()
        const match = page.getByTestId('email-blacklist-matched-users')
        await match.getByText(credentials.email,{exact:true}).waitFor()
        await page.keyboard.press('Escape')
        await match.waitFor({state:'hidden'})
        await request(server.base,'/api/v1/auth/me','GET',member.access_token)
        await page.getByTestId('email-blacklist-check').click()
        await match.getByText(credentials.email,{exact:true}).waitFor()
        const [response] = await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/users/batch-disable'),
          page.getByTestId('email-blacklist-disable-confirm').click()
        ])
        assert.equal(response.status(),200)
        assert.equal((await response.json()).data.affected,1)
        const denied=await fetch(server.base+'/api/v1/auth/me',{headers:{Authorization:'Bearer '+member.access_token}})
        assert.ok([401,403].includes(denied.status))
        console.log('PASS '+width+'px: saved, deferred, checked again, confirmed and denied old session')
      } finally {await page.close()}
    }
    const listRoute='/api/v1/admin/settings/registration-email-blacklist'
    const emails=Array.from({length:20000},(_,i)=>'limit.'+i+'@example.test')
    const token=server.auth.access_token
    const full=await request(server.base,listRoute,'PUT',token,{emails})
    assert.deepEqual(full.emails,emails)
    await request(server.base,listRoute,'PUT',token,{emails:[...emails,'overflow@example.test']},400)
    assert.deepEqual((await request(server.base,listRoute,'GET',token)).emails,emails)
    const repeated=Array(20000).fill(server.auth.user.id)
    const disable='/api/v1/admin/users/batch-disable'
    assert.equal((await request(server.base,disable,'POST',token,{user_ids:repeated})).affected,0)
    await request(server.base,disable,'POST',token,{user_ids:[...repeated,'']},400)
    console.log('PASS 20,000 entries and identifiers, excess rejected, prior list and admin preserved')
  } finally {
    await browser.close()
    for(const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
