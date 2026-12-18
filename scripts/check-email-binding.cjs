const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2])
    const member = {email:'member@oidc-connect.invalid',password:randomUUID()}
    await server.call('admin/users','POST',member)
    for (const [account,width,bound] of [[server.admin,1280,true],[member,390,false]]) {
      const auth = await request(server.base,'/api/v1/auth/login','POST',null,account)
      const page = await open(browser,server.base,auth,width)
      try {
        const [reply] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/auth/me'),
          page.goto(server.base+'/profile'),
        ])
        assert.equal(reply.status(),200)
        assert.equal((await reply.json()).data.email_bound,bound)
        await page.getByTestId('profile-binding-email-status').getByText(bound ? 'Bound' : 'Not bound',{exact:true}).waitFor()
        console.log('PASS',width,'profile displays expected email binding state')
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
