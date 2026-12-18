// Disposable local Docker site. All credentials exist only in memory and its anonymous volumes.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { docker, site, request } = require('./local-proxy-site.cjs')
const containers = []
let passed = 0
function pass(name) { console.log('PASS', ++passed, name) }
async function run() {
  const {base,call,auth} = await site(containers,process.argv[2])
  const member = {email:'member@example.test',password:randomUUID()}
  await call('admin/users','POST',member)
  const user = await request(base,'/api/v1/auth/login','POST',null,member)
  const api = base + '/api/v1/admin/'
  const search = 'settings/web-search-emulation/test'
  const check = async (path, method, key, body, expected, jwt = false) => {
    const res = await fetch(api+path,{method,headers:{'Content-Type':'application/json',
      ...(jwt ? {Authorization:'Bearer '+key} : {'x-api-key':key})},body:JSON.stringify(body)})
    assert.equal(res.status,expected,`${method} ${path.split('/')[0]} expected ${expected}, got ${res.status}`)
    const data = await res.json()
    if (path.includes('/model-fingerprint') && expected === 200) assert.match(res.headers.get('cache-control'),/no-store/)
    return data
  }
  await check(search,'POST',user.access_token,{},403,true)
  const failed = await check(search,'POST',auth.access_token,{},400,true)
  assert.match(failed.message,/Web search test failed: no available provider/)
  pass('web search admin error and member denial')
  const secret=randomUUID()
  const group=await call('admin/groups','POST',{name:'Scoped group',platform:'openai'})
  const other=await call('admin/groups','POST',{name:'Outside group',platform:'openai'})
  const flag='openai_ignore_default_service_tier_downgrade'
  const row=(name,g)=>({name,platform:'openai',type:'apikey',group_ids:[g.id],concurrency:2,priority:1,
    credentials:{api_key:randomUUID(),base_url:'https://relay.example.test/v1'},extra:{[flag]:true}})
  const a=await call('admin/accounts','POST',row('Primary',group))
  const b=await call('admin/accounts','POST',row('Outside',other))
  const path = 'accounts/'+a.id, outside = 'accounts/'+b.id
  const get = () => call('admin/'+path,'GET')
  assert.equal((await get()).extra[flag],true)
  await check('accounts','POST',auth.access_token,{...row('Official',group),credentials:{api_key:randomUUID()}},400,true)
  await check(path,'PUT',auth.access_token,{extra:{auto_reset_credit_enabled:true}},400,true)
  pass('custom tier billing and non-OAuth reset restrictions')
  const issue=async (...permissions)=>(await call('admin/settings/admin-api-keys','POST',{
    name:randomUUID(),enabled:true,policy:{rules:[{platforms:['openai'],group_ids:[group.id],account_types:['apikey'],permissions}]}
  })).key
  const login=await issue('accounts.login.write')
  const read=await issue('accounts.fingerprint.read')
  const write=await issue('accounts.fingerprint.write')
  const patch={credentials:{login_password:secret}}
  const result=await check(path,'PUT',login,patch,200)
  assert.ok(!JSON.stringify(result).includes(secret))
  assert.ok((await call('admin/'+path+'/login-credentials','GET')).login_password===secret)
  await check(outside,'PUT',login,patch,404)
  await check(path,'PUT',login,{credentials:{api_key:randomUUID()}},403)
  await check(path,'PUT',login,{credentials:{login_password:'x'.repeat(4097)}},400)
  await check(path,'PUT',read,patch,403)
  pass('write-only login, byte limit and isolation by group and permission')
  const fp=path+'/model-fingerprint'
  for (const suffix of ['','/history','/schedule']) {
    const data=await check(fp+suffix,'GET',read,undefined,200)
    assert.ok(!JSON.stringify(data).includes(secret))
    await check(outside+'/model-fingerprint'+suffix,'GET',read,undefined,404)
  }
  await check(fp,'GET',login,undefined,403)
  await check(fp,'GET',user.access_token,undefined,403,true)
  pass('fingerprint private read, history, schedule and member denial')
  const schedule={enabled:false,tests_per_day:3,time_window:{start_hour:9,end_hour:17,timezone:'Asia/Shanghai'}}
  await check(fp+'/schedule','PUT',read,schedule,403)
  await check(fp+'/schedule','PUT',write,schedule,200)
  await check(outside+'/model-fingerprint/schedule','PUT',write,schedule,404)
  const saved=(await check(fp+'/schedule','GET',read,undefined,200)).data
  assert.deepEqual(saved.time_window,schedule.time_window)
  assert.equal(saved.tests_per_day,3)
  await check(fp,'POST',write,{},403)
  pass('schedule write and readback without manual run privileges')
  await call('admin/'+path,'PUT',{credentials:{base_url:'https://api.openai.com/v1'}})
  assert.ok(!(await get()).extra[flag])
  pass('changing endpoint clears obsolete billing override')
  const catalog=await call('admin/settings/email-templates','GET')
  assert.deepEqual(catalog.locales,['en','zh'])
  assert.ok(catalog.events.length>0 && catalog.templates.length===2*catalog.events.length)
  await check('settings/email-templates','GET',user.access_token,undefined,403,true)
  pass('mail template catalog loads both languages and rejects member access')
}
run().catch(e=>{console.error(e.message, e.stack.split('\n').filter(s=>s.includes('at run')).join(' '));process.exitCode=1})
  .finally(()=>{for(const id of containers.reverse()) docker('rm','-fv',id)})
