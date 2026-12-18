// End-to-end recovery from synthetic provider failures on a private Docker volume.
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')
const nodeImage = 'node:22-bookworm-slim'
const origin = 'http://127.0.0.1:19094'
const root = '/api/v1/admin/accounts/'

function provider() {
  const statuses = {account:429, model:503, official:429, missing:404, auth:401, billing:402, forbidden:403, overload:529, ok:200}
  require('node:http').createServer(async (req,res) => {
    const paid = req.url === '/v1/messages'
    if ((!paid && req.url !== '/v1/messages/count_tokens?beta=true') || req.method !== 'POST') return res.writeHead(404).end()
    let body = ''
    for await (const part of req) body += part
    const {model,messages} = JSON.parse(body)
    const mode = messages[0].content
    if (!Object.hasOwn(statuses,mode) || !['claude-a','claude-b','claude-haiku-4-5-20251001'].includes(model)) return res.writeHead(400).end()
    console.log(mode,model)
    const headers = {'content-type':'application/json'}
    if (mode === 'official') {
      headers['anthropic-ratelimit-unified-5h-surpassed-threshold'] = 'true'
      headers['anthropic-ratelimit-unified-5h-reset'] = String(Math.floor(Date.now()/1000)+600)
    }
    const message = {account:'BUSY-account',model:'MODEL busy',official:'busy-account',missing:'unknown model'}[mode] || mode
    const success = paid ? {id:'fixture',model,type:'message',role:'assistant',content:[{type:'text',text:'hi'}],
      usage:{input_tokens:50,output_tokens:70}} : {input_tokens:23}
    res.writeHead(statuses[mode],headers).end(JSON.stringify(mode === 'ok' ? success :
      {error:{type:'api_error',message:message+' '+process.env.PRIVATE_MARKER}}))
  }).listen(19094,'127.0.0.1',() => console.log('ready'))
}

async function recoverInBrowser(browser,base,old,row,width,failWrites,count) {
  const page = await open(browser,base,old.auth,width)
  try {
    await page.goto(base+'/admin/accounts')
    const entry = page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr').filter({hasText:row.name})
    const badge = entry.getByTitle('View temp unschedulable details',{exact:true})
    const modal = page.getByRole('dialog')
    const button = modal.getByRole('button',{name:'Recover State',exact:true})
    const path = root+row.id+'/recover-state'
    const reply = () => page.waitForResponse(r => new URL(r.url()).pathname === path && r.request().method() === 'POST')
    const show = async () => {
      await badge.click()
      await modal.getByText('busy-account',{exact:true}).waitFor()
      await modal.getByText('Upstream returned HTTP 429',{exact:true}).waitFor()
      await modal.getByText('429',{exact:true}).waitFor()
    }
    await show()
    await modal.locator('button.btn-secondary').click()
    await modal.waitFor({state:'hidden'})
    await show()
    if (width === 1280) {
      failWrites(true)
      try {
        const [failed] = await Promise.all([reply(),button.click()])
        assert.equal(failed.status(),503)
        await modal.locator('button.btn-primary:not(:disabled)').waitFor()
        const state = await request(base,root+row.id+'/temp-unschedulable','GET',old.auth.access_token)
        assert.equal(state.active,true)
      } finally { failWrites(false) }
    }
    let release
    const waiting = new Promise(ok => { release = ok })
    await page.route('**'+path,async route => { await waiting; await route.continue() },{times:1})
    const pending = reply()
    try {
      await button.click()
      await modal.locator('button[aria-busy="true"]:disabled').waitFor()
    } finally { release() }
    const response = await pending
    assert.equal(response.status(),200)
    assert.equal((await response.json()).data.schedulable,width !== 390)
    await modal.waitFor({state:'hidden'})
    await badge.waitFor({state:'hidden'})
    await page.reload()
    await entry.waitFor()
    assert.equal(await badge.count(),0)
    await count('ok',width === 390 ? 503 : 200)
  } finally { await page.close() }
}

async function main() {
  const [image,previous] = process.argv.slice(2)
  assert.ok(image && previous,'Pass current and previous local images')
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  const containers = []
  try {
    const old = await site(containers,previous)
    const user = {email:'member@example.test',password:randomUUID()}
    await old.call('admin/users','POST',{...user,balance:1,balance_type:'recharge'})
    await old.call('admin/settings','PUT',{allow_ungrouped_key_scheduling:true})
    const member = await request(old.base,'/api/v1/auth/login','POST',null,user)
    const personal = await request(old.base,'/api/v1/keys','POST',member.access_token,{name:'fixture'})
    const paidModel = 'claude-haiku-4-5-20251001'
    const creds = {api_key:randomUUID(),base_url:origin,model_mapping:{alias:'claude-a',alias2:'claude-a',other:'claude-b',[paidModel]:paidModel},
      temp_unschedulable_enabled:true,temp_unschedulable_rules:[
        {error_code:429,duration_minutes:10,keywords:['busy-account'],scope:'account'},
        {error_code:503,duration_minutes:10,keywords:['model busy']}]}
    const account = {name:'Recovery fixture',platform:'anthropic',type:'apikey',credentials:creds}
    assert.equal((await old.call('admin/accounts/data','POST',{data:{accounts:[account],proxies:[]}})).account_created,1)
    const [row] = (await old.call('admin/accounts','GET')).items
    const path = root+row.id
    for (const schedulable of [false,true]) await old.call('admin/accounts/'+row.id+'/schedulable','POST',{schedulable})
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const shared = ['--volumes-from',old.id]
    const db = (code,arg) => docker('run','--rm','--network','none',...shared,'--user','10001:10001',nodeImage,'node','--disable-warning=ExperimentalWarning','-e',
      "const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite');db.exec('PRAGMA busy_timeout=5000');"+code,arg)
    const eventCount = () => Number(db("console.log(db.prepare('SELECT count(*) AS n FROM account_scheduler_events WHERE account_id=?').get(process.argv[1]).n)",row.id))
    assert.equal(eventCount(),2)
    const waitForCleanup = async () => {
      const deadline = Date.now()+30000
      while (eventCount() > 0) {
        assert.ok(Date.now()<deadline,'scheduler did not retire the account notifications')
        await new Promise(ok => setTimeout(ok,250))
      }
    }
    const server = start(containers,image,[...shared,'-e','EASYAPI_ANTHROPIC_ORIGIN='+origin,'-e','EASYAPI_PAID_MESSAGES=1'])
    let base = await address(server)
    const marker = 'synthetic-private-'+randomUUID()
    const side = docker('run','-d','--read-only','--cap-drop=ALL','--network','container:'+server,'-e','PRIVATE_MARKER='+marker,
      nodeImage,'node','-e','('+provider.toString()+')()')
    containers.push(side)
    for (let i=0;i<100 && !docker('logs',side).includes('ready');i++) await new Promise(ok => setTimeout(ok,100))
    assert.equal(docker('logs',side),'ready')
    const admin = (suffix='',method='GET',body) => request(base,path+suffix,method,old.auth.access_token,body)
    const failWrites = on => db('db.exec(process.argv[1])',on
      ? "CREATE TRIGGER refuse_recover BEFORE UPDATE OF temp_unschedulable_until ON upstream_account_data WHEN OLD.temp_unschedulable_until IS NOT NULL AND NEW.temp_unschedulable_until IS NULL BEGIN SELECT RAISE(ABORT,'fixture'); END"
      : "DROP TRIGGER refuse_recover")
    const count = async (mode,status,model='alias') => {
      const res = await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':personal.key,'content-type':'application/json'},
        body:JSON.stringify({model,messages:[{role:'user',content:mode}]}),signal:AbortSignal.timeout(10000)})
      assert.equal(res.status,status,'count '+mode+' '+model)
      const body = await res.json()
      if (status === 200) assert.equal(body.input_tokens,23)
      assert.ok(!JSON.stringify(body).includes(marker))
    }
    for (const width of [1280,390]) {
      const denied = await open(browser,base,member,width)
      await denied.goto(base+'/admin/accounts')
      await denied.waitForURL(url => !url.pathname.startsWith('/admin'))
      await denied.close()
      await count('account',429)
      const state = await admin('/temp-unschedulable')
      assert.equal(state.state.until_unix-state.state.triggered_at_unix,600)
      assert.ok(!JSON.stringify(await admin()).includes(marker))
      await request(base,path+'/recover-state','POST',member.access_token,{},403)
      await request(base,path+'/temp-unschedulable','GET',member.access_token,undefined,403)
      if (width === 390) await admin('/schedulable','POST',{schedulable:false})
      await recoverInBrowser(browser,base,old,row,width,failWrites,count)
      if (width === 390) await admin('/schedulable','POST',{schedulable:true})
    }
    console.log('PASS desktop and mobile recovery dialog, close, failure and retry, busy state, manual suspension and member permissions')
    await count('model',503)
    const hits = () => docker('logs',side).split(/\r?\n/).length
    const before = hits()
    await count('ok',503,'alias2')
    assert.equal(hits(),before)
    await count('ok',200,'other')
    const exported = await request(base,root+'data?ids='+row.id,'GET',old.auth.access_token)
    const reason = JSON.parse(exported.accounts[0].extra.model_rate_limits['claude-a'].reason)
    assert.equal(reason.rule_index,1)
    assert.equal(reason.scope,'model')
    assert.equal(reason.matched_keyword,'model busy')
    assert.ok(!JSON.stringify(exported).includes(marker))
    await admin('/temp-unschedulable','DELETE')
    await count('missing',404)
    const missing = (await admin()).extra.model_rate_limits['claude-a']
    assert.equal(Date.parse(missing.rate_limit_reset_at)-Date.parse(missing.rate_limited_at),1800_000)
    await count('ok',503,'alias2')
    await count('ok',200,'other')
    await admin('/clear-rate-limit','POST')
    await count('official',429)
    assert.equal((await admin('/temp-unschedulable')).active,false)
    assert.ok((await admin()).rate_limit_reset_at)
    const menu = await open(browser,base,old.auth,1280)
    try {
      await menu.goto(base+'/admin/accounts')
      await menu.locator('tbody tr').filter({hasText:account.name}).locator('.views-admin-accounts-view__action-9').click()
      const reply = menu.waitForResponse(r => new URL(r.url()).pathname === path+'/recover-state')
      await menu.getByRole('button',{name:'Recover State',exact:true}).click()
      assert.equal((await reply).status(),200)
    } finally { await menu.close() }
    await count('overload',529)
    assert.ok((await admin()).overload_until)
    await admin('/recover-state','POST')
    for (const [mode,code] of [['auth',401],['billing',402],['forbidden',403]]) {
      await count(mode,code)
      assert.equal((await admin('/clear-rate-limit','POST')).status,'error')
      assert.equal((await admin('/clear-error','POST')).status,'active')
      await admin('/schedulable','POST',{schedulable:true})
      await count('ok',200)
    }
    const debitCount = () => Number(db("console.log(db.prepare('SELECT count(*) AS n FROM wallet_usage_debits').get().n)",''))
    const send = async (mode,id,status) => {
      const res = await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':personal.key,'content-type':'application/json','idempotency-key':id},
        body:JSON.stringify({model:paidModel,messages:[{role:'user',content:mode}],max_tokens:80}),signal:AbortSignal.timeout(10000)})
      assert.equal(res.status,status,'Messages '+mode)
      const message = await res.json()
      assert.ok(!JSON.stringify(message).includes(marker))
      if (status === 200) assert.equal(message.usage.output_tokens,70)
    }
    await send('account','rule-reject',429)
    assert.equal((await admin('/temp-unschedulable')).state.matched_keyword,'busy-account')
    await count('ok',503)
    assert.equal(debitCount(),0)
    await admin('/recover-state','POST')
    await send('ok','rule-success',200)
    await send('ok','rule-success',409)
    assert.equal(debitCount(),1)
    console.log('PASS paid Messages triggers the same account rule, refusal has no debit, recovered call settles once')
    console.log('PASS model scope and shared aliases, official 429 priority, menu recovery, 404/529/401/402/403 and protected diagnostics')
    await count('account',429)
    const last = await admin('/temp-unschedulable')
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    const snapshotContainsMarker = db("console.log(require('node:fs').readFileSync('/data/after.sqlite').includes(Buffer.from(process.argv[1])))",marker)
    assert.equal(snapshotContainsMarker,'false')
    await waitForCleanup()
    db(`db.exec("CREATE TABLE fixture_recovery_events(account_id TEXT); CREATE TRIGGER capture_recovery_event AFTER INSERT ON account_scheduler_events WHEN NEW.event_type='account_changed' BEGIN INSERT INTO fixture_recovery_events VALUES(NEW.account_id); END")`,row.id)
    await admin('/recover-state','POST')
    const checks = JSON.parse(db(`console.log(JSON.stringify({
      published:db.prepare('SELECT count(*) n FROM fixture_recovery_events WHERE account_id=?').get(process.argv[1]).n,
      integrity:db.prepare('PRAGMA quick_check').get().quick_check,foreignKeys:db.prepare('PRAGMA foreign_key_check').all().length}))`,row.id))
    assert.deepEqual(checks,{published:1,integrity:'ok',foreignKeys:0})
    await waitForCleanup()
    const logs = spawnSync('docker',['logs',server],{encoding:'utf8'})
    assert.equal(logs.status,0)
    assert.ok(!logs.stdout.includes(marker) && !logs.stderr.includes(marker))
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    assert.equal((await admin('/temp-unschedulable')).active,false)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    const bad = spawnSync('docker',['run','--rm','--network','none',...shared,'-e',key,previous,'restore','/data/after.sqlite','/data/incompatible'],{encoding:'utf8'})
    assert.equal(bad.status,1)
    assert.match(bad.stderr,/snapshot schema is newer/)
    for (const [snap,tag] of [['before',previous],['after',image]]) {
      const dest = '/data/restore-'+snap
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+snap+'.sqlite',dest)
      const restored = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR='+dest])
      const target = await address(restored)
      const jwt = (await request(target,'/api/v1/auth/login','POST',null,old.admin)).access_token
      const detail = await request(target,path,'GET',jwt)
      assert.equal(detail.id,row.id)
      assert.equal(detail.schedulable,true)
      if (snap === 'after') {
        assert.deepEqual(await request(target,path+'/temp-unschedulable','GET',jwt),last)
        assert.equal((await request(target,path+'/recover-state','POST',jwt)).status,'active')
        assert.equal((await request(target,path+'/temp-unschedulable','GET',jwt)).active,false)
      } else { assert.ok(!detail.temp_unschedulable_until) }
      docker('stop',restored)
    }
    console.log('PASS historical and pending events, SQLite integrity, hard restart, active reason restore, 0069 rollback and incompatible 0070 rejection')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
  }
}
main().catch(e => {console.error(e.message);process.exitCode=1})
