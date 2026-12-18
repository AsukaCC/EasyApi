// Compare an optional prior web build with the new UI, both on disposable sites.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { mkdirSync } = require('node:fs')
const { chromium } = require('playwright')
const { docker, site, request, open } = require('./local-proxy-site.cjs')
const containers = []
const dir='docs/evidence/v99'
const [image,old]=process.argv.slice(2)
async function check(browser,before) {
  const {auth,base,call}=await site(containers,image,before?['--volume','/data','--volume',old+':/srv/web:ro']:undefined)
  const member={email:'member@example.test',password:randomUUID()}
  await call('admin/users','POST',member)
  const user=await request(base,'/api/v1/auth/login','POST',null,member)
  for (const name of ['North','South']) await call('admin/accounts','POST',{
    name,platform:'openai',type:'apikey',priority:1,concurrency:2,
    credentials:{api_key:randomUUID(),base_url:'https://relay.example.test/v1'}})
  for (const width of [1280,390]) {
    const page=await open(browser,base,auth,width)
    const label=before?'before':'after'
    const shot=async (name)=>{
      await page.evaluate(()=>document.fonts.ready)
      await page.screenshot({path:`${dir}/${name}-${label}-${width}.png`,animations:'disabled',mask:[page.locator('input[type=password]')]})
    }
    page.setDefaultTimeout(10000)
    await page.goto(base+'/admin/affiliates/settings')
    await page.locator('.affiliate-settings__reward-grid').waitFor({state:'attached'})
    if(!before) {
      for(const role of ['inviter','invitee']) for(const field of ['points','validity-days']) {
        const control=page.locator(`#affiliate-${role}-${field}`)
        await control.waitFor()
        const rect=await control.boundingBox()
        assert.ok(rect && rect.x>=0 && rect.x+rect.width<=width, 'Reward input exceeds the viewport')
      }
      await page.locator('#affiliate-invitee-points').fill('8.75')
      assert.equal(await page.locator('#affiliate-invitee-points').inputValue(),'8.75')
    }
    await shot('rewards')
    await page.goto(base+'/admin/accounts')
    await page.getByText('North',{exact:true}).first().waitFor()
    if(width===390){
      await page.getByRole('button',{name:'Select all results (2)',exact:true}).click()
    } else for(const name of ['North','South']){
      const row=page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})})
      await row.getByRole('checkbox').check()
    }
    await page.getByRole('button',{name:'Bulk Edit',exact:true}).click()
    const dialog=page.getByRole('dialog')
    await dialog.locator('#bulk-edit-priority-enabled').waitFor({state:'attached'})
    if(!before) await dialog.getByText('Update relay tier billing',{exact:true}).waitFor()
    await shot('billing')
    await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
    await dialog.waitFor({state:'hidden'})
    if(!before){
      // Isolate the browser batch logic from paid model discovery and scheduling.
      const assigned=[]
      await page.route('**/model-fingerprint/**',async route=>{
        const url=new URL(route.request().url())
        if(url.pathname.endsWith('/api-keys')) return route.fulfill({json:{code:0,data:[{id:'sample',name:'Demo access'}]}})
        if(url.pathname.endsWith('/models')) return route.fulfill({json:{code:0,data:[{id:'gpt-6.3-astra',display_name:'Demo Astra',reasoning_levels:['high']}]}})
        if(url.pathname.endsWith('/schedule')&&route.request().method()==='PUT'){
          const payload=route.request().postDataJSON()
          assigned.push({path:url.pathname,payload})
          if(assigned.length===2) return route.fulfill({status:400,json:{code:400,reason:'INVALID_MODEL',message:'fixture'}})
          return route.fulfill({json:{code:0,data:payload}})
        }
        return route.fallback()
      })
      await page.getByRole('button',{name:'Bulk model attribution'}).click()
      await dialog.getByText('Disable scheduled tests').waitFor()
      await shot('attribution')
      const selects=dialog.locator('.bulk-fingerprint .select-trigger')
      await selects.nth(1).click()
      await page.getByText('Demo access',{exact:true}).last().click()
      await selects.nth(3).click()
      await page.getByText('Demo Astra',{exact:true}).last().click()
      await dialog.getByRole('button',{name:'Apply to 2 accounts'}).click()
      await dialog.getByText(/1 succeeded, 1 failed/).waitFor()
      assert.equal(new Set(assigned.map(a=>a.path)).size,2)
      assert.ok(assigned.every(({payload:p})=>p.enabled && p.options.api_key_id==='sample' && p.options.model_id==='gpt-6.3-astra'))
      assert.equal(await dialog.locator('li.failed').count(),1)
      await dialog.getByRole('button',{name:'Close',exact:true}).last().click()
      await dialog.waitFor({state:'hidden'})
      if(width===1280) assert.equal(await page.locator('tbody input:checked').count(),1)
    }
    await page.goto(base+'/admin/usage')
    await page.waitForLoadState('networkidle')
    assert.equal(new URL(page.url()).pathname,'/admin/usage')
    await shot('admin-usage')
    await page.close()
    const regular=await open(browser,base,user,width)
    await regular.goto(base+'/usage')
    await regular.waitForLoadState('networkidle')
    assert.equal(new URL(regular.url()).pathname,'/usage')
    await regular.screenshot({path:`${dir}/member-usage-${label}-${width}.png`,animations:'disabled'})
    await regular.close()
    console.log('PASS',label,width,'account selections and role-specific usage pages')
  }
}
async function run(){
  mkdirSync(dir,{recursive:true})
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
  try{if(old)await check(browser,true);await check(browser,false)}finally{await browser.close()}
}
run().catch(e=>{console.error(e.message.slice(0,480));process.exitCode=1}).finally(()=>{for(const id of containers.reverse())docker('rm','-fv',id)})
