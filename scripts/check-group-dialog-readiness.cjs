const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const path = require('node:path')
const {chromium} = require('playwright')
const {site, request, docker} = require('./local-proxy-site.cjs')

async function main() {
  const [image, phase] = process.argv.slice(2)
  assert(['before','after'].includes(phase))
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,image)
    const member = {email:'member@example.test',password:randomUUID()}
    const user = await server.call('admin/users','POST',member)
    const auth = await request(server.base,'/api/v1/auth/login','POST',null,member)
    await request(server.base,'/api/v1/admin/users/'+user.id,'PUT',auth.access_token,{allowed_groups:[]},403)
    for (const width of [1280,390]) {
      const page = await browser.newPage({locale:'zh-CN',viewport:{width,height:844},serviceWorkers:'block'})
      try {
        await page.route('**/*',r=>new URL(r.request().url()).origin===server.base?r.continue():r.abort())
        await page.goto(server.base+'/login')
        await page.evaluate(auth=>{
          localStorage.setItem('auth_token',auth.access_token)
          localStorage.setItem('auth_user',JSON.stringify(auth.user))
          localStorage.setItem('admin_guide_'+auth.user.id+'_admin_v4_interactive','true')
        },server.auth)
        await page.goto(server.base+'/admin/users')
        const row = page.locator('.data-table__row, .data-table__mobile-card').filter({hasText:member.email})
        const open = async () => {
          const trigger = row.locator('.action-menu-trigger')
          await trigger.scrollIntoViewIfNeeded()
          await trigger.click({trial:true})
          await trigger.click()
          await page.locator('.action-menu-content').getByRole('button',{name:'分组',exact:true}).click()
        }
        const catalog = '**/api/v1/admin/groups?*'
        const intercepted = new Promise(resolve=>page.route(catalog,route=>resolve(route)))
        await open()
        const route = await intercepted
        const dialog = page.getByRole('dialog')
        const save = dialog.getByRole('button',{name:'保存',exact:true})
        assert.equal(await save.isDisabled(),phase==='after')
        await dialog.screenshot({path:path.resolve(__dirname,'../docs/evidence',`group-load-${phase}-${width}.png`)})
        await route.fulfill({status:503,json:{code:503,message:'fixture offline'}})
        await dialog.getByText('无可用分组',{exact:true}).waitFor()
        assert.equal(await save.isDisabled(),phase==='after')
        if (phase==='after') {
          await dialog.getByRole('button',{name:'取消',exact:true}).click()
          await page.unroute(catalog)
          await open()
          const changed = page.waitForResponse(r=>r.request().method()==='PUT' && new URL(r.url()).pathname==='/api/v1/admin/users/'+user.id)
          await save.click()
          const reply = await changed
          assert.equal(reply.status(),200)
          assert.deepEqual(reply.request().postDataJSON(),{allowed_groups:[]})
        }
        console.log('PASS',phase,width,'group dialog readiness')
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
