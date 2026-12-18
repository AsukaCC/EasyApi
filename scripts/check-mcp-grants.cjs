const assert = require('node:assert/strict')
const {execFileSync} = require('node:child_process')
const {mkdtemp, rm} = require('node:fs/promises')
const {tmpdir} = require('node:os')
const path = require('node:path')
const {chromium} = require('playwright')
const {site,open,docker,address,request} = require('./local-proxy-site.cjs')

async function main() {
  const folder=await mkdtemp(path.join(tmpdir(),'easyapi-grants-'))
  const containers=[]
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server=await site(containers,process.argv[2],['--volume',folder+':/data'])
    docker('stop',server.id)
    execFileSync('sqlite3',[path.join(folder,'easyapi.sqlite'),`
      INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,created_at_us,expires_at_us)
      SELECT 'fixture-'||width,'fixture','Project '||width,u.id,0,'https://example.test/mcp','user',1,2
      FROM users u CROSS JOIN (SELECT 1280 width UNION ALL SELECT 390) WHERE role='admin'`])
    docker('start',server.id)
    const base=await address(server.id)
    const auth=await request(base,'/api/v1/auth/login','POST',null,server.admin)
    for (const width of [1280,390]) {
      const rows = await request(base,'/api/v1/user/mcp/grants','GET',auth.access_token)
      assert.equal(rows.length,2,'test server must read the two synthetic grants')
      const page=await open(browser,base,auth,width)
      try {
        const [loaded] = await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/mcp/grants'),
          page.goto(base+'/settings/mcp')
        ])
        assert.equal(loaded.status(),200)
        const row=page.getByRole('listitem').filter({hasText:'Project '+width})
        const action=row.getByRole('button')
        await action.click()
        await page.getByRole('dialog').getByRole('button',{name:/cancel/i}).click()
        await action.click()
        const [reply]=await Promise.all([
          page.waitForResponse(r=>r.request().method()==='DELETE' && new URL(r.url()).pathname==='/api/v1/user/mcp/grants/fixture-'+width),
          page.getByTestId('confirm-revoke').click()
        ])
        assert.equal(reply.status(),200)
        await page.reload()
        await row.getByText('Revoked',{exact:true}).waitFor()
        assert.equal(await action.count(),0)
        console.log('PASS '+width+'px: listed, cancelled, confirmed, reloaded revoked state')
      } finally {await page.close()}
    }
  } finally {
    await browser.close()
    for(const id of containers.reverse()) docker('rm','-fv',id)
    await rm(folder,{recursive:true,force:true})
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
