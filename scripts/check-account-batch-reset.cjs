// Original accounts page and an isolated SQLite volume, with synthetic records only.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

const nodeImage = 'node:22-bookworm-slim'
const root = '/api/v1/admin/accounts'
const batch = root+'/batch-clear-error'
const origin = 'http://127.0.0.1:19095'
const search = 'Filtered batch'
const totalFiltered = 1001

function provider() {
  require('node:http').createServer(async (req,res) => {
    const paid = req.url === '/v1/messages'
    if (!paid && req.url !== '/v1/messages/count_tokens?beta=true') return res.writeHead(404).end()
    let body = ''
    for await (const data of req) body += data
    const input = JSON.parse(body)
    const status = {deny:401,billing:402,forbidden:403}[input.messages[0].content] || 200
    res.writeHead(status,{'content-type':'application/json'})
    const success = paid ? {id:'fixture',type:'message',model:input.model,role:'assistant',
      content:[{type:'text',text:'ok'}],usage:{input_tokens:50,output_tokens:70}} : {input_tokens:7}
    res.end(JSON.stringify(status !== 200 ? {error:{message:'synthetic rejection'}} : success))
  }).listen(19095,'127.0.0.1',() => console.log('ready'))
}

async function submit(page,accept) {
  const confirmation = page.waitForEvent('dialog').then(async dialog => {
    assert.equal(dialog.type(),'confirm')
    if (accept) await dialog.accept()
    else await dialog.dismiss()
  })
  const response = accept ? page.waitForResponse(r => new URL(r.url()).pathname === batch && r.request().method() === 'POST') : null
  await Promise.all([confirmation,page.getByRole('button',{name:'Reset Status',exact:true}).click()])
  if (!response) return
  const r = await response
  assert.equal(r.status(),200)
  return {ids:r.request().postDataJSON().account_ids,result:(await r.json()).data}
}

async function selectedRows(browser,base,old,ids,sql,detail) {
  const page = await open(browser,base,old.auth,1280)
  try {
    await page.goto(base+'/admin/accounts')
    const selected = ['A chosen','B chosen'].map(name =>
      page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})}).getByRole('checkbox'))
    for (const box of selected) await box.check()
    await page.getByText('2 account(s) selected',{exact:true}).waitFor()
    let posts = 0
    page.on('request',r => { if (new URL(r.url()).pathname === batch && r.method() === 'POST') posts++ })
    await submit(page,false)
    assert.equal((await detail(ids.a)).status,'error')
    assert.equal(posts,0)
    sql("CREATE TRIGGER refuse_selected BEFORE UPDATE OF status ON upstream_account_data WHEN (SELECT name FROM upstream_accounts WHERE id=NEW.account_id)='B chosen' BEGIN SELECT RAISE(ABORT,'synthetic'); END")
    try {
      const {ids:sent,result} = await submit(page,true)
      assert.deepEqual(sent.sort(),[ids.a,ids.b].sort())
      assert.deepEqual(result,{total:2,success:1,failed:1,errors:[{account_id:ids.b,error:'Account or proxy storage unavailable'}]})
      await page.getByText('Partially completed: 1 succeeded, 1 failed',{exact:true}).first().waitFor()
      await page.getByText('2 account(s) selected',{exact:true}).waitFor()
      assert.ok(await selected[0].isChecked() && await selected[1].isChecked())
      const a = await detail(ids.a)
      const b = await detail(ids.b)
      assert.equal(a.status,'active')
      assert.equal(a.schedulable,false)
      assert.equal(b.status,'error')
      assert.ok(b.overload_until)
    } finally { sql('DROP TRIGGER refuse_selected') }
    const retried = await submit(page,true)
    assert.deepEqual(retried.result,{total:2,success:2,failed:0,errors:null})
    await page.getByText('Successfully reset 2 account(s) status',{exact:true}).first().waitFor()
    await page.getByRole('button',{name:'Reset Status',exact:true}).waitFor({state:'hidden'})
    assert.equal(posts,2)
    assert.equal((await detail(ids.b)).overload_until,null)
    assert.equal((await detail(ids.b)).schedulable,false)
    assert.equal((await detail(ids.c)).status,'error')
    console.log('PASS desktop cancel, actual per-account rollback, retained selection, retry and cleared selection')
  } finally { await page.close() }
}

async function filteredRows(browser,base,old,allIds) {
  const page = await open(browser,base,old.auth,390)
  try {
    await page.goto(base+'/admin/accounts')
    await page.getByPlaceholder('Search accounts...').fill(search)
    const all = page.getByRole('button',{name:'Select all results ('+totalFiltered+')',exact:true})
    await all.waitFor()
    const pages = []
    page.on('request',r => {
      const u = new URL(r.url())
      if (u.pathname === root && u.searchParams.get('lite') === '1' && u.searchParams.get('page_size') === '1000') {
        assert.equal(u.searchParams.get('search'),search)
        pages.push(Number(u.searchParams.get('page')))
      }
    })
    // Exercise both the card's original checkbox and the all-results control.
    const first = page.locator('.data-table__mobile-card').first().getByRole('checkbox')
    await first.check()
    await page.getByText('1 account(s) selected',{exact:true}).waitFor()
    await all.click()
    await page.getByText('All '+totalFiltered+' account(s) selected',{exact:true}).waitFor()
    assert.deepEqual(pages,[1,2])
    const began = performance.now()
    const {ids,result} = await submit(page,true)
    const elapsed = ((performance.now()-began)/1000).toFixed(3)
    assert.deepEqual(ids.sort(),allIds.toSorted())
    assert.deepEqual(result,{total:totalFiltered,success:totalFiltered,failed:0,errors:null})
    await page.getByRole('button',{name:'Reset Status',exact:true}).waitFor({state:'hidden'})
    assert.equal(await first.isChecked(),false)
    console.log('PASS mobile card, two filtered ID pages, '+totalFiltered+' account resets in '+elapsed+' s including browser confirmation')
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
    const first = {name:'A chosen',platform:'anthropic',type:'apikey',credentials:{api_key:randomUUID(),base_url:origin}}
    const second = {name:'B chosen',platform:'openai',type:'oauth',credentials:{refresh_token:randomUUID()}}
    const make = name => ({name,platform:'openai',type:'apikey',credentials:{api_key:randomUUID()}})
    const accounts = [first,second,make('C retained'),...Array.from({length:totalFiltered},(_,i)=>make(search+' '+i))]
    assert.equal((await old.call('admin/accounts/data','POST',{data:{accounts,proxies:[]}})).account_created,accounts.length)
    const shared = ['--volumes-from',old.id]
    const db = (stmt,mode,directory='/data') => docker('run','--rm','--network','none','--user','10001:10001',...shared,nodeImage,'node',
      '--disable-warning=ExperimentalWarning','-e',`const db=new(require('node:sqlite').DatabaseSync)(process.argv[3]+'/easyapi.sqlite',{readOnly:process.argv[2]==='read'});
      if(process.argv[2]==='read') console.log(JSON.stringify(db.prepare(process.argv[1]).all())); else db.exec(process.argv[1]);`,stmt,mode,directory)
    const sql = stmt => db(stmt,'exec')
    const rows = (stmt,directory) => JSON.parse(db(stmt,'read',directory))
    const wallets = directory => rows('SELECT * FROM wallet_balances ORDER BY user_id',directory)
    const ledger = directory => rows('SELECT * FROM wallet_usage_debits ORDER BY key_id,request_tag',directory)
    const opening = wallets()
    const ids = Object.fromEntries(rows("SELECT name,id FROM upstream_accounts WHERE name IN ('A chosen','B chosen','C retained')").map(r=>[r.name[0].toLowerCase(),r.id]))
    const filtered = rows("SELECT id FROM upstream_accounts WHERE name LIKE 'Filtered batch %'").map(x=>x.id)
    const exportOne = (target,token) => request(target,root+'/data?ids='+ids.b,'GET',token)
    const saved = (await exportOne(old.base,old.auth.access_token)).accounts[0]
    sql("UPDATE upstream_account_data SET status='error',overload_until=unixepoch()+3600,schedulable=0 WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name IN ('B chosen','C retained'))")
    sql("UPDATE upstream_account_data SET status='inactive' WHERE account_id IN (SELECT id FROM upstream_accounts WHERE name LIKE 'Filtered batch %')")
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const server = start(containers,image,[...shared,'-e','EASYAPI_ANTHROPIC_ORIGIN='+origin,'-e','EASYAPI_PAID_MESSAGES=1'])
    let base = await address(server)
    const side = docker('run','-d','--network','container:'+server,'--read-only','--cap-drop=ALL',nodeImage,'node','-e','('+provider.toString()+')()')
    containers.push(side)
    for (let i=0;i<100 && !docker('logs',side).includes('ready');i++) await new Promise(ok=>setTimeout(ok,100))
    assert.equal(docker('logs',side),'ready')
    const detail = id => request(base,root+'/'+id,'GET',old.auth.access_token)
    const count = async (content,status) => {
      const r = await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'content-type':'application/json','x-api-key':personal.key},
        body:JSON.stringify({model:'sample',messages:[{role:'user',content}]}),signal:AbortSignal.timeout(10000)})
      assert.equal(r.status,status)
      if (status===200) assert.deepEqual(await r.json(),{input_tokens:7})
    }
    const history = async (target,token) => {
      const page = await request(target,'/api/v1/usage','GET',token)
      // The nested user profile is loaded live and may have a newer login timestamp after restore.
      page.items = page.items.map(({user,...usage}) => ({...usage,user:{id:user.id,email:user.email,balance:user.balance}}))
      return page
    }
    const paid = await fetch(base+'/v1/messages',{method:'POST',headers:{'x-api-key':personal.key,
      'content-type':'application/json','idempotency-key':'before-reset'},body:JSON.stringify({
        model:'claude-haiku-4-5-20251001',messages:[{role:'user',content:'paid'}],max_tokens:80})})
    assert.equal(paid.status,200)
    const priorHistory = await history(base,member.access_token)
    assert.equal(priorHistory.total,1)
    const priorLedger = ledger()
    assert.equal(priorLedger.length,1)
    assert.ok(BigInt(priorLedger[0].amount.replace('.','')) < 0n)
    const charged = wallets()
    assert.notDeepEqual(charged,opening)
    await count('deny',401)
    assert.equal((await detail(ids.a)).schedulable,false)
    await request(base,batch,'POST',member.access_token,{account_ids:[ids.a,ids.b]},403)
    for (const width of [390,1280]) {
      const denied = await open(browser,base,member,width)
      await denied.goto(base+'/admin/accounts')
      await denied.waitForURL(u=>!u.pathname.startsWith('/admin'))
      await denied.close()
    }
    await selectedRows(browser,base,old,ids,sql,detail)
    await count('ok',503)
    await request(base,root+'/'+ids.a+'/schedulable','POST',old.auth.access_token,{schedulable:true})
    await count('ok',200)
    for (const [mode,code] of [['billing',402],['forbidden',403]]) {
      await count(mode,code)
      const blocked = await detail(ids.a)
      assert.equal(blocked.status,'error')
      assert.equal(blocked.schedulable,false)
      assert.equal((await request(base,batch,'POST',old.auth.access_token,{account_ids:[ids.a]})).success,1)
      await count('ok',503)
      await request(base,root+'/'+ids.a+'/schedulable','POST',old.auth.access_token,{schedulable:true})
    }
    await filteredRows(browser,base,old,filtered)
    assert.deepEqual(await history(base,member.access_token),priorHistory)
    assert.deepEqual(ledger(),priorLedger)
    assert.deepEqual(wallets(),charged)
    assert.equal(rows("SELECT count(*) AS n FROM upstream_account_data WHERE status='active'")[0].n,totalFiltered+2)
    assert.equal((await detail(ids.c)).status,'error')
    assert.ok(JSON.stringify((await exportOne(base,old.auth.access_token)).accounts[0])===JSON.stringify(saved))
    assert.deepEqual(rows('PRAGMA quick_check'),[{quick_check:'ok'}])
    assert.deepEqual(rows('PRAGMA foreign_key_check'),[])
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    assert.equal((await detail(ids.b)).schedulable,false)
    assert.equal((await detail(ids.b)).status,'active')
    assert.deepEqual(await history(base,member.access_token),priorHistory)
    assert.deepEqual(ledger(),priorLedger)
    assert.deepEqual(wallets(),charged)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [snapshot,tag] of [['before',previous],['after',previous],['after',image]]) {
      const dest='/data/'+snapshot+'-'+(tag===image?'new':'old')
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+snapshot+'.sqlite',dest)
      const restored=start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR='+dest])
      const target=await address(restored)
      const fresh=await request(target,'/api/v1/auth/login','POST',null,old.admin)
      const read=id=>request(target,root+'/'+id,'GET',fresh.access_token)
      assert.equal((await read(ids.b)).status,snapshot==='before'?'error':'active')
      assert.equal((await read(ids.b)).schedulable,false)
      assert.equal((await read(ids.c)).status,'error')
      assert.ok(JSON.stringify((await exportOne(target,fresh.access_token)).accounts[0])===JSON.stringify(saved))
      const restoredUser = await request(target,'/api/v1/auth/login','POST',null,user)
      const restoredHistory = await history(target,restoredUser.access_token)
      if (snapshot==='after') assert.deepEqual(restoredHistory,priorHistory)
      else assert.equal(restoredHistory.total,0)
      assert.deepEqual(ledger(dest),snapshot==='after' ? priorLedger : [])
      assert.deepEqual(wallets(dest),snapshot==='after' ? charged : opening)
      if (tag===image) assert.equal((await request(target,batch,'POST',fresh.access_token,{account_ids:[ids.c]})).success,1)
      docker('stop',restored)
    }
    console.log('PASS permanent 401/402/403 require manual re-enable, paid usage and debit preserved, role boundaries, same OAuth file, SIGKILL, 0070 backup and old/new image restore')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
  }
}
main().catch(e=>{console.error(e.message);process.exitCode=1})
