// Synthetic credentials and disposable local Docker volumes only.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, request, docker, open } = require('./local-proxy-site.cjs')
const containers = []
const [image, previousWeb] = process.argv.slice(2)
const rule = (name, coefficient, stack) => ({name, enabled:true, start_at:'2020-01-01T00:00:00Z',
  end_at:'2099-01-01T00:00:00Z',discount_coefficient:coefficient,apply_user_multiplier:stack})
async function exercise(before=false) {
  const { auth, base, call } = await site(containers,image,before?['--volume','/data','--volume',previousWeb+':/srv/web:ro']:undefined)
  const member={email:'member@example.test',password:randomUUID()}
  await call('admin/users','POST',member)
  const user=await request(base,'/api/v1/auth/login','POST',null,member)
  const group=await call('admin/groups','POST',{name:'North',platform:'openai',rate_multiplier:1})
  const other=await call('admin/groups','POST',{name:'South',platform:'openai',is_exclusive:true})
  const add=(name,g)=>call('admin/accounts','POST',{name,platform:'openai',type:'apikey',priority:1,concurrency:2,
    credentials:{api_key:randomUUID(),base_url:'https://relay.example.test/v1'},group_ids:[g.id]})
  const a=await add('First',group), b=await add('Second',other)
  const path='admin/accounts/'+a.id, login=path+'/login-credentials'
  const bulk=(mode,status=200)=>request(base,'/api/v1/admin/accounts/bulk-update','POST',auth.access_token,
    {account_ids:[a.id,b.id],extra:{request_integrity_mode:mode}},status)
  const readMode=async id=>(await call('admin/accounts/'+id,'GET')).extra?.request_integrity_mode
  assert.equal(await readMode(a.id),undefined)
  await bulk('enforce')
  await bulk('invalid',400)
  for(const account of [a,b])assert.equal(await readMode(account.id),'enforce')
  await bulk('off')
  assert.equal(await readMode(b.id),'off')
  console.log('PASS OpenAI strict mode defaults, batch validation and readback')
  const key=async permission=>(await call('admin/settings/admin-api-keys','POST',{
    name:randomUUID(),enabled:true,policy:{rules:[{platforms:['openai'],group_ids:[group.id],account_types:['apikey'],permissions:[permission]}]}
  })).key
  const read=await key('accounts.login.read'),write=await key('accounts.login.write')
  const secret=randomUUID()
  await call(path,'PUT',{credentials:{login_password:secret}})
  const scoped=async (route,credential,status,method='GET')=>{
    const response=await fetch(base+'/api/v1/'+route,{method,headers:{'x-api-key':credential,'Content-Type':'application/json'},body:method==='GET'?undefined:JSON.stringify({credentials:{login_password:randomUUID()}})})
    assert.equal(response.status,status,`${method} scoped login`)
    if(status===200){
      assert.match(response.headers.get('cache-control'),/no-store/)
      const {data}=await response.json()
      assert.ok(data.login_password===secret && !('api_key' in data))
    } else assert.ok(!(await response.text()).includes(secret))
  }
  await scoped(login,read,200)
  await scoped(login,write,403)
  await scoped(login,await key('accounts.read'),403)
  await scoped('admin/accounts/'+b.id+'/login-credentials',read,404)
  await scoped(path,read,403,'PUT')
  await request(base,'/api/v1/'+login,'GET',user.access_token,undefined,403)
  console.log('PASS independent scoped login read, membership, redaction and no-store')
  for(const g of [group,other]) await call('admin/groups/'+g.id,'PUT',{dynamic_rate_rules:[rule('Plain',0.65),rule('Stacked',0.5,true)]})
  const offers=await request(base,'/api/v1/user/dynamic-rate-offers','GET',user.access_token)
  assert.deepEqual(offers.map(o=>[o.group_id,o.rule_name,o.apply_user_multiplier]),[[group.id,'Stacked',true]])
  console.log('PASS member offer visibility and stacked rule selection')
  const levels=await call('admin/users/level-rules','GET')
  const level=levels.find(l=>l.enabled)
  const price=async multiplier=>{
    await call('admin/users/level-rules/'+level.id,'PUT',{tiers:level.tiers.map(t=>({...t,default_multiplier:multiplier}))})
    const rates=await request(base,'/api/v1/groups/rates','GET',user.access_token)
    return rates[group.id]
  }
  assert.equal(await price(0.8),0.4)
  assert.equal(await price(1.5),0.65)
  const api=await request(base,'/api/v1/keys','POST',user.access_token,{name:'fixture',group_id:group.id})
  const billing=await fetch(base+'/v1/easysub2api/billing',{headers:{'x-api-key':api.key}}).then(r=>r.json())
  assert.deepEqual([billing.user_level_multiplier,billing.user_rate_multiplier,billing.effective_rate_multiplier],[1.5,1,0.65])
  await price(0.8)
  console.log('PASS overlapping rule ranking, missing flag and key billing factors')
  if (!before) {
    const route='admin/groups/'+group.id
    const scoped={...rule('Model',0.3),model:'  Alias/A  '}
    await call(route,'PUT',{dynamic_rate_rules:[rule('Stacked',0.5,true),scoped,{...rule('Other',0.6),model:'Alias/A'}]})
    const summaries=await call(route+'/dynamic-rate-usage','GET')
    assert.deepEqual(summaries.map(s=>s.model),[undefined,'Alias/A','Alias/A'])
    for (const model of ['prefix-*','first\nsecond','x'.repeat(513)]) {
      await request(base,'/api/v1/'+route,'PUT',auth.access_token,{dynamic_rate_rules:[{...scoped,model}]},500)
    }
    const rows=await request(base,'/api/v1/user/dynamic-rate-offers','GET',user.access_token)
    assert.deepEqual(rows.map(o=>[o.model,o.rule_name]),[[undefined,'Stacked'],['Alias/A','Model']])
    assert.equal(await price(0.8),0.4)
    console.log('PASS exact model rules, summary, invalid IDs, default fallback and offer scopes')
  }
  if(!process.env.CHROME_BIN)return
  const browser=await require('playwright').chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const label=before?'before':'after'
    for(const width of [1280,390]) {
      const page=await open(browser,base,auth,width)
      page.setDefaultTimeout(10000)
      await page.goto(base+'/admin/accounts')
      await page.getByText('First',{exact:true}).first().waitFor()
      if(width===390) await page.getByRole('button',{name:'Select all results (2)',exact:true}).click()
      else for(const name of ['First','Second']) await page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})}).getByRole('checkbox').check()
      await page.getByRole('button',{name:'Bulk Edit',exact:true}).click()
      const dialog=page.getByRole('dialog')
      const anchor=before?dialog.getByText('Update relay tier billing',{exact:true}):dialog.getByRole('switch',{name:'Update strict mode for selected accounts',exact:true})
      await anchor.evaluate(el=>el.scrollIntoView({block:'center'}))
      if(!before){
        await anchor.click()
        assert.equal(await anchor.getAttribute('aria-checked'),'true')
        const toggle=dialog.getByRole('switch',{name:'Strict mode',exact:true})
        await toggle.click()
        assert.equal(await toggle.getAttribute('aria-checked'),'true')
      }
      await page.screenshot({path:`docs/evidence/v101/strict-${label}-${width}.png`,animations:'disabled',mask:[page.locator('input[type=password]')]})
      await page.close()
      const regular=await open(browser,base,user,width)
      await regular.goto(base+'/dashboard')
      const offer=regular.locator('.dashboard-dynamic-rate-offer__discount')
      await offer.first().waitFor({timeout:10000})
      assert.equal(await offer.count(),before ? 1 : 2)
      if(!before){
        assert.match(await offer.first().getAttribute('title'),/user/i)
        assert.deepEqual(await regular.locator('.dashboard-dynamic-rate-offer__model').allTextContents(),['Group default','Alias/A'])
        assert.equal(await regular.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
      }
      await regular.waitForLoadState('networkidle')
      await regular.locator('.dashboard-dynamic-rate-offer').evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}))
      const box=await offer.first().boundingBox()
      assert.ok(box && box.y>0 && box.y<regular.viewportSize().height)
      await regular.screenshot({path:`docs/evidence/v101/offers-${label}-${width}.png`,animations:'disabled'})
      await regular.close()
      console.log('PASS',label,width,'admin bulk edit and member dashboard')
    }
  } finally {await browser.close()}
}
async function run(){if(previousWeb)await exercise(true);await exercise()}
run().catch(e=>{console.error(e.message.slice(0,1000),e.stack.split('\n').filter(s=>s.includes('at exercise')).join(' '));process.exitCode=1})
  .finally(()=>{for(const id of containers.reverse())docker('rm','-fv',id)})
