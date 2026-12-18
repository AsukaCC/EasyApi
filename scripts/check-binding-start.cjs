const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {execFileSync} = require('node:child_process')
const {mkdtemp, rm} = require('node:fs/promises')
const {tmpdir} = require('node:os')
const path = require('node:path')
const {chromium} = require('playwright')
const {site, open, docker, address, request} = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  const directory = await mkdtemp(path.join(tmpdir(),'easyapi-oidc-'))
  try {
    const server = await site(containers, process.argv[2], ['--volume',directory+':/data',
      '--env','OIDC_CONNECT_ENABLED=true','--env','OIDC_CONNECT_PROVIDER_NAME=Example Identity'])
    const member = {email:'member@example.test', password:randomUUID()}
    await server.call('admin/users', 'POST', member)
    for (const [account,width] of [[server.admin,1280],[member,390]]) {
      const auth = await request(server.base,'/api/v1/auth/login','POST',null,account)
      const page = await open(browser,server.base,auth,width)
      try {
        const settings = await request(server.base,'/api/v1/settings/public','GET')
        assert(settings.oidc_oauth_enabled)
        assert.equal(settings.oidc_oauth_provider_name,'Example Identity')
        // Stop at the provider handoff. Cookie preparation goes to the real service.
        const next = '**/api/v1/auth/oauth/oidc/bind/start?*'
        await page.route(next,route => route.fulfill({status:200,body:'fixture'}))
        await page.goto(server.base+'/profile')
        const button = page.getByTestId('profile-binding-oidc-action')
        await button.waitFor()
        assert((await button.innerText()).includes('Example Identity'))
        const [prepared,destination] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname==='/api/v1/auth/oauth/bind-token'),
          page.waitForRequest(next),
          button.click(),
        ])
        assert.equal(prepared.status(),204)
        const url = new URL(destination.url())
        assert.equal(url.searchParams.get('intent'),'bind_current_user')
        assert.equal(url.searchParams.get('redirect'),'/profile')
        const cookie = (await page.context().cookies(url.href)).find(c=>c.name==='oauth_bind_access_token')
        assert(cookie && cookie.httpOnly && cookie.sameSite==='Lax' && cookie.path==='/api/v1/auth/oauth')
        assert(cookie.value===auth.access_token)
        const logout = await page.request.post(server.base+'/api/v1/auth/logout',{data:{refresh_token:auth.refresh_token}})
        assert.equal(logout.status(),200)
        assert(!(await page.context().cookies(url.href)).some(c=>c.name==='oauth_bind_access_token'))
        console.log('PASS',width,'original bind button, scoped cookie, provider handoff and logout')
      } finally { await page.close() }
    }
    docker('stop',server.id)
    execFileSync('sqlite3',[path.join(directory,'easyapi.sqlite'),"UPDATE panel_settings SET oidc_connect_enabled=0,oidc_connect_provider_name='   ' WHERE singleton=1"])
    docker('start',server.id)
    const base = await address(server.id)
    const disabled = await request(base,'/api/v1/settings/public','GET')
    assert.equal(disabled.oidc_oauth_enabled,false)
    assert.equal(disabled.oidc_oauth_provider_name,'Example Identity')
    const auth = await request(base,'/api/v1/auth/login','POST',null,member)
    const page = await open(browser,base,auth,390)
    try {
      await page.goto(base+'/profile')
      await page.getByTestId('profile-binding-oidc-status').waitFor()
      await page.getByRole('heading',{name:'Example Identity',exact:true}).waitFor()
      assert.equal(await page.getByTestId('profile-binding-oidc-action').count(),0)
      console.log('PASS explicit database disable and deployment name fallback on original profile')
    } finally { await page.close() }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    await rm(directory,{recursive:true,force:true})
  }
}
main().catch(e=>{console.error(e.message);process.exitCode=1})
