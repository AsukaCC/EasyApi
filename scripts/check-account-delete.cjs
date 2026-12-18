// Local Docker rehearsal of the original accounts page, using only disposable data.
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { isDeepStrictEqual } = require('node:util')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/accounts'
const batch = root + '/batch-delete'
const runtime = 'node:22-bookworm-slim'
const origin = 'http://127.0.0.1:19096'

function provider() {
  let release
  require('node:http').createServer(async (req,res) => {
    if (req.url === '/release' && release) {
      release()
      return res.end()
    }
    if (req.method !== 'POST' || req.url !== '/v1/messages') return res.writeHead(404).end()
    let body = ''
    for await (const chunk of req) body += chunk
    const input = JSON.parse(body)
    if (input.messages[0].content === 'wait') {
      console.log('waiting')
      await new Promise(done => { release = done })
    }
    res.writeHead(200,{'content-type':'application/json'})
    res.end(JSON.stringify({id:'fixture',type:'message',model:input.model,role:'assistant',
      content:[{type:'text',text:'ok'}],usage:{input_tokens:50,output_tokens:70}}))
  }).listen(19096,'127.0.0.1',() => console.log('ready'))
}

async function waitLog(id,line) {
  for (let i = 0; i < 100; i++) {
    if (docker('logs',id).split('\n').includes(line)) return
    await new Promise(done => setTimeout(done,100))
  }
  throw new Error('Local upstream did not reach '+line)
}

async function exercisePage(page,width,ids,sql,beforeSingle,afterSingle) {
  const row = name => page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card')
    .filter({has:page.getByText(name,{exact:true})})
  const singleName = width === 1280 ? 'A paid' : 'Mobile single'
  const single = row(singleName)
  const remove = () => single.locator('.views-admin-accounts-view__action-8').click()
  const dialog = page.getByRole('dialog')
  const writes = []
  page.on('request',req => {
    const path = new URL(req.url()).pathname
    if (req.method() === 'DELETE' || path === batch && req.method() === 'POST') writes.push(path)
  })
  await remove()
  await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
  await dialog.waitFor({state:'hidden'})
  assert.deepEqual(writes,[])
  await remove()
  await beforeSingle()
  const [singleResponse] = await Promise.all([
    page.waitForResponse(r => r.request().method() === 'DELETE' && new URL(r.url()).pathname === root+'/'+ids[singleName]),
    dialog.getByRole('button',{name:'Delete',exact:true}).click()
  ])
  assert.equal(singleResponse.status(),200)
  await afterSingle()
  await single.waitFor({state:'detached'})

  const blockedName = 'Blocked '+width
  const otherName = 'Selected '+width
  const blocked = row(blockedName).getByRole('checkbox')
  await blocked.check()
  await row(otherName).getByRole('checkbox').check()
  const toolbar = page.getByRole('button',{name:'Bulk Delete',exact:true})
  const submit = async accepted => {
    const confirmation = page.waitForEvent('dialog').then(d => accepted ? d.accept() : d.dismiss())
    const response = accepted ? page.waitForResponse(r => new URL(r.url()).pathname === batch && r.request().method() === 'POST') : null
    await Promise.all([confirmation,toolbar.click()])
    if (response) {
      const r = await response
      assert.equal(r.status(),200)
      return (await r.json()).data
    }
  }
  await submit(false)
  assert.equal(writes.length,1)
  assert.ok(await blocked.isChecked())
  sql("CREATE TRIGGER refuse_one_delete BEFORE UPDATE OF deleted_at ON upstream_accounts WHEN OLD.name LIKE 'Blocked %' BEGIN SELECT RAISE(ABORT,'fixture'); END")
  try {
    const mixed = await submit(true)
    assert.deepEqual(mixed,{total:2,success:1,failed:1,success_ids:[ids[otherName]],failed_ids:[ids[blockedName]],
      errors:[{account_id:ids[blockedName],error:'internal error'}]})
    await page.getByText('Partially completed: 1 succeeded, 1 failed',{exact:true}).first().waitFor()
    await page.getByText('1 account(s) selected',{exact:true}).waitFor()
    await row(otherName).waitFor({state:'detached'})
    assert.ok(await blocked.isChecked())
  } finally { sql('DROP TRIGGER refuse_one_delete') }
  const retried = await submit(true)
  assert.deepEqual(retried,{total:1,success:1,failed:0,success_ids:[ids[blockedName]],failed_ids:[],errors:[]})
  await toolbar.waitFor({state:'hidden'})
  assert.equal(writes.length,3)
  console.log('PASS '+width+'px original single and bulk confirmations, cancel, failed-only selection and retry')
}

async function shadowBackup(browser,base,auth,width) {
  const page=await open(browser,base,auth,width)
  try {
    await page.goto(base+'/admin/accounts')
    const row=page.locator(width===390 ? '.data-table__mobile-card' : 'tbody tr').filter({has:page.getByText('Shadow',{exact:true})})
    await row.getByRole('checkbox').check()
    await page.locator('.views-admin-accounts-view__action[aria-expanded]').click()
    await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-5)').click()
    const [download]=await Promise.all([
      page.waitForEvent('download'),
      page.getByRole('button',{name:'Confirm Export',exact:true}).click()
    ])
    try {
      const chunks=[]
      for await (const chunk of await download.createReadStream()) chunks.push(chunk)
      const data=JSON.parse(Buffer.concat(chunks))
      assert.equal(data.accounts.length,0)
      assert.equal(data.proxies.length,0)
      assert.equal(data.skipped_shadows,1)
      await page.getByText(/Data exported\. Skipped 1 spark shadow account/).first().waitFor()
    } finally { await download.delete() }
  } finally { await page.close() }
}

async function interruptBatch(browser,server,url,auth,adminLogin,dir,run,rows) {
  const count = 2000
  const prefix = 'Interrupted account'
  const accounts = Array.from({length:count},(_,i) => ({
    name:prefix+' '+i,platform:'openai',type:'apikey',credentials:{api_key:randomUUID()}
  }))
  const token = auth.access_token
  assert.equal((await request(url,root+'/data','POST',token,{data:{accounts,proxies:[]}})).account_created,count)
  run("DELETE FROM account_scheduler_events WHERE event_type='account_changed' AND account_id IN (SELECT id FROM upstream_accounts WHERE name LIKE 'Interrupted account %')",'write',dir)
  // Test the native plan/result cleanup for each independently committed account.
  run("INSERT INTO scheduled_test_plans(id,account_id) SELECT id,id FROM upstream_accounts WHERE name LIKE 'Interrupted account %'",'write',dir)
  run("INSERT INTO scheduled_test_results(id,plan_id) SELECT id,id FROM scheduled_test_plans WHERE id NOT IN (SELECT id FROM scheduled_test_results)",'write',dir)
  const all = rows("SELECT id FROM upstream_accounts WHERE name LIKE 'Interrupted account %' ORDER BY id",dir).map(r=>r.id)
  const page = await open(browser,url,auth,390)
  try {
    await page.goto(url+'/admin/accounts')
    await page.getByPlaceholder('Search accounts...').fill(prefix)
    await page.getByRole('button',{name:'Select all results ('+count+')',exact:true}).click()
    await page.getByText('All '+count+' account(s) selected',{exact:true}).waitFor()
    const [sent] = await Promise.all([
      page.waitForRequest(req=>req.method()==='POST' && new URL(req.url()).pathname===batch),
      page.waitForEvent('dialog').then(dialog=>dialog.accept()),
      page.getByRole('button',{name:'Bulk Delete',exact:true}).click()
    ])
    assert.deepEqual(sent.postDataJSON().account_ids.sort(),all)
    const search = root+'?search=Interrupted%20account&page_size=1&lite=1'
    const deadline = Date.now()+30000
    let left = count
    while (left === count && Date.now()<deadline) {
      left = (await request(url,search,'GET',token)).total
    }
    assert.ok(left>0 && left<count,'expected at least one committed and one pending delete')
    docker('kill','--signal=KILL',server)
    docker('start',server)
    const restarted = await address(server)
    const fresh = await request(restarted,'/api/v1/auth/login','POST',null,adminLogin)
    const active = rows("SELECT id FROM upstream_accounts WHERE name LIKE 'Interrupted account %' AND deleted_at IS NULL ORDER BY id",dir).map(r=>r.id)
    assert.ok(active.length>0 && active.length<=left)
    const check = rows(`SELECT count(*) AS n FROM upstream_accounts a WHERE name LIKE 'Interrupted account %' AND
      ((a.deleted_at IS NULL) != EXISTS(SELECT 1 FROM scheduled_test_plans p WHERE p.account_id=a.id)
      OR (a.deleted_at IS NULL) != EXISTS(SELECT 1 FROM scheduled_test_results r WHERE r.id=a.id))`,dir)
    assert.equal(check[0].n,0)
    const retry=await request(restarted,batch,'POST',fresh.access_token,{account_ids:all})
    const pending = new Set(active)
    const committed = all.filter(id=>!pending.has(id))
    assert.deepEqual(retry.success_ids,active)
    assert.deepEqual(retry.failed_ids,committed)
    assert.deepEqual(retry.errors,committed.map(id=>({account_id:id,error:'account not found'})))
    assert.equal((await request(restarted,search,'GET',fresh.access_token)).total,0)
    const archived = rows(`SELECT count(*) AS n, count(DISTINCT e.account_id) AS notified,
      count(p.id) AS plans, count(r.id) AS results FROM upstream_accounts a
      LEFT JOIN fixture_archive_events e ON e.account_id=a.id
      LEFT JOIN scheduled_test_plans p ON p.account_id=a.id
      LEFT JOIN scheduled_test_results r ON r.id=a.id
      WHERE a.name LIKE 'Interrupted account %' AND a.deleted_at IS NOT NULL`,dir)
    assert.deepEqual(archived,[{n:count,notified:count,plans:0,results:0}])
    assert.deepEqual(rows('PRAGMA foreign_key_check',dir),[])
    console.log('PASS mobile selected all '+count+' filtered accounts; SIGKILL after '+committed.length+' committed, replay deleted remaining '+active.length)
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
    const names = ['Shadow','Mobile single','Blocked 390','Blocked 1280','Selected 390','Selected 1280','Keep']
    const accounts = names.map(name => ({name,platform:'openai',type:'oauth',credentials:{refresh_token:randomUUID()}}))
    accounts.push({name:'A paid',platform:'anthropic',type:'apikey',credentials:{api_key:randomUUID(),base_url:origin}})
    const proxy = await old.call('admin/proxies','POST',{name:'bound',protocol:'http',host:'127.0.0.1',port:1})
    const receipt = await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts}})
    assert.equal(receipt.account_created,accounts.length)
    const shared = ['--volumes-from',old.id]
    const run = (stmt,mode,directory='/data',args=[]) => docker('run','--rm','--network','none','--user','10001:10001',...shared,
      runtime,'node','--disable-warning=ExperimentalWarning','-e',`const [stmt,mode,dir,args]=process.argv.slice(1);
      const db=new(require('node:sqlite').DatabaseSync)(dir+'/easyapi.sqlite',{readOnly:mode==='read'});
      db.exec('PRAGMA busy_timeout=5000'); const q=db.prepare(stmt); if(mode==='read')console.log(JSON.stringify(q.all(...JSON.parse(args))));else q.run(...JSON.parse(args));`,
      stmt,mode,directory,JSON.stringify(args))
    const sql = (stmt,...args) => run(stmt,'write','/data',args)
    const rows = (stmt,directory) => JSON.parse(run(stmt,'read',directory))
    const ids = Object.fromEntries(rows('SELECT name,id FROM upstream_accounts').map(r => [r.name,r.id]))
    sql("UPDATE upstream_accounts SET parent_account_id=?,quota_dimension='spark' WHERE id=?",ids['A paid'],ids.Shadow)
    sql("UPDATE upstream_accounts SET proxy_id=? WHERE name IN ('Shadow','Keep')",proxy.id)
    sql("INSERT INTO groups(id,name) VALUES('sg','Shadow group')")
    sql("INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,'sg')",ids.Shadow)
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const server = start(containers,image,[...shared,'-e','EASYAPI_ANTHROPIC_ORIGIN='+origin,'-e','EASYAPI_PAID_MESSAGES=1'])
    let base = await address(server)
    // Capture archive publications in the synthetic database before the consumer retires them.
    sql("CREATE TABLE fixture_archive_events(account_id TEXT NOT NULL,payload TEXT NOT NULL)")
    sql(`CREATE TRIGGER capture_archive_event AFTER INSERT ON account_scheduler_events
      WHEN NEW.event_type='account_changed' AND EXISTS(SELECT 1 FROM upstream_accounts WHERE id=NEW.account_id AND deleted_at IS NOT NULL)
      BEGIN INSERT INTO fixture_archive_events VALUES(NEW.account_id,NEW.payload); END`)
    const side = docker('run','-d','--network','container:'+server,'--cap-drop=ALL','--read-only',runtime,'node','-e','('+provider.toString()+')()')
    containers.push(side)
    await waitLog(side,'ready')
    const admin = (url,method='GET',body) => request(base,url,method,old.auth.access_token,body)
    const linked = () => admin('/api/v1/admin/proxies/'+proxy.id+'/accounts')
    const exportOne = name => admin(root+'/data?ids='+ids[name])
    const liveShadow = await exportOne('Shadow')
    assert.equal(liveShadow.accounts.length,0)
    assert.equal(liveShadow.proxies.length,0)
    assert.equal(liveShadow.skipped_shadows,1)
    const visible = await admin(root+'/data?search=Shadow')
    assert.equal(visible.skipped_shadows,1)
    assert.equal(visible.accounts.length,0)
    for (const width of [390,1280]) await shadowBackup(browser,base,old.auth,width)
    const kept = (await exportOne('Keep')).accounts
    assert.deepEqual((await linked()).map(r=>r.id).sort(),[ids.Shadow,ids.Keep].sort())
    sql("INSERT INTO scheduled_test_plans(id,account_id) SELECT id,id FROM upstream_accounts")
    sql("INSERT INTO scheduled_test_results(id,plan_id) SELECT id,id FROM scheduled_test_plans")
    const paid = (content,id) => fetch(base+'/v1/messages',{method:'POST',headers:{'content-type':'application/json','x-api-key':personal.key,'idempotency-key':id},
      body:JSON.stringify({model:'claude-haiku-4-5-20251001',max_tokens:80,messages:[{role:'user',content}]}),signal:AbortSignal.timeout(35000)})
    assert.equal((await paid('first','first')).status,200)
    const ledger = dir => rows('SELECT * FROM wallet_usage_debits ORDER BY created_at_us',dir)
    const wallets = dir => rows('SELECT * FROM wallet_balances ORDER BY user_id',dir)
    const initial = ledger()
    assert.equal(initial.length,1)
    assert.ok(BigInt(initial[0].amount.replace('.','')) < 0n)
    const history = (url,token) => request(url,'/api/v1/usage','GET',token)
    const firstHistory = await history(base,member.access_token)
    assert.equal(firstHistory.total,1)
    const managerHistoryPath='/api/v1/admin/usage?scope=regular&account_id='+ids['A paid']
    const priorManagerHistory=await admin(managerHistoryPath)
    assert.equal(priorManagerHistory.total,1)
    const {account: liveAccount,...priorManagerRecord}=priorManagerHistory.items[0]
    assert.deepEqual(liveAccount,{id:ids['A paid'],name:'A paid'})
    let pending
    for (const width of [1280,390]) {
      const denied = await open(browser,base,member,width)
      await denied.goto(base+'/admin/accounts')
      await denied.waitForURL(url => !url.pathname.startsWith('/admin'))
      await denied.close()
      await request(base,root+'/'+ids.Keep,'DELETE',member.access_token,undefined,403)
      await request(base,batch,'POST',member.access_token,{account_ids:[ids.Keep]},403)
      const page = await open(browser,base,old.auth,width)
      try {
        await page.goto(base+'/admin/accounts')
        await exercisePage(page,width,ids,sql,async () => {
          if (width === 1280) {
            pending = paid('wait','ongoing')
            await waitLog(side,'waiting')
          }
        },async () => {
          if (width === 1280) {
            docker('exec',side,'node','-e',"fetch('http://127.0.0.1:19096/release').then(r=>{if(!r.ok)process.exit(1)})")
            assert.equal((await pending).status,200)
            assert.equal((await paid('after','new')).status,503)
          }
        })
      } finally { await page.close() }
    }
    const finalLedger = ledger()
    assert.equal(finalLedger.length,2)
    assert.deepEqual(finalLedger[0],initial[0])
    assert.equal(finalLedger[0].recharge_after,finalLedger[1].recharge_before)
    assert.equal(finalLedger[0].amount,finalLedger[1].amount)
    const finalWallets = wallets()
    const finalHistory = await history(base,member.access_token)
    assert.equal(finalHistory.total,2)
    assert.ok(finalHistory.items.some(r=>r.id===firstHistory.items[0].id))
    const archivedHistory=await admin(managerHistoryPath)
    assert.equal(archivedHistory.total,2)
    const archivedRecord=archivedHistory.items.find(row=>row.id===priorManagerRecord.id)
    assert.deepEqual(archivedRecord,priorManagerRecord)
    assert.ok(archivedHistory.items.every(row=>row.account_id===ids['A paid'] && !row.account))
    assert.deepEqual(rows("SELECT account_id,state FROM message_calls"),Array(2).fill({account_id:ids['A paid'],state:'settled'}))
    assert.deepEqual((await linked()).map(r=>r.id),[ids.Keep])
    const deletedShadow = await exportOne('Shadow')
    assert.deepEqual(deletedShadow.accounts,[])
    assert.ok(!('skipped_shadows' in deletedShadow))
    assert.ok(isDeepStrictEqual((await exportOne('Keep')).accounts,kept))
    const state = dir => ({
      active:rows('SELECT id FROM upstream_accounts WHERE deleted_at IS NULL',dir),
      plans:rows('SELECT id FROM scheduled_test_plans',dir), results:rows('SELECT id FROM scheduled_test_results',dir),
      groups:rows('SELECT group_id FROM upstream_account_groups',dir),
      events:rows("SELECT account_id,payload FROM fixture_archive_events WHERE payload!='null'",dir)
    })
    const finalState={active:[{id:ids.Keep}],plans:[{id:ids.Keep}],results:[{id:ids.Keep}],groups:[],
      events:[{account_id:ids.Shadow,payload:'{"group_ids":["sg"]}'}]}
    assert.deepEqual(state(),finalState)
    assert.deepEqual(rows('PRAGMA quick_check'),[{quick_check:'ok'}])
    assert.deepEqual(rows('PRAGMA foreign_key_check'),[])
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base=await address(server)
    assert.deepEqual((await admin(root)).items.map(r=>r.id),[ids.Keep])
    assert.deepEqual(state(),finalState)
    assert.deepEqual(ledger(),finalLedger)
    const key='EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    const bad=spawnSync('docker',['run','--rm','--network','none',...shared,'-e',key,previous,'restore','/data/after.sqlite','/data/incompatible'],{encoding:'utf8'})
    assert.equal(bad.status,1)
    assert.match(bad.stderr,/snapshot schema is newer/)
    for (const [snapshot,tag] of [['before',previous],['after',image]]) {
      const dir='/data/restore-'+snapshot
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+snapshot+'.sqlite',dir)
      const restored=start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR='+dir])
      const url=await address(restored)
      const auth=await request(url,'/api/v1/auth/login','POST',null,old.admin)
      const ordinary=await request(url,'/api/v1/auth/login','POST',null,user)
      const listing=await request(url,root,'GET',auth.access_token)
      const restoredUsage=await history(url,ordinary.access_token)
      if (snapshot==='before') {
        assert.equal(listing.total,accounts.length)
        assert.equal(restoredUsage.total,0)
        assert.deepEqual(ledger(dir),[])
      } else {
        assert.deepEqual(listing.items.map(r=>r.id),[ids.Keep])
        assert.deepEqual(state(dir),finalState)
        assert.deepEqual(ledger(dir),finalLedger)
        assert.deepEqual(wallets(dir),finalWallets)
        assert.deepEqual(await request(url,managerHistoryPath,'GET',auth.access_token),archivedHistory)
        assert.deepEqual(restoredUsage.items.map(r=>r.id),finalHistory.items.map(r=>r.id))
        await interruptBatch(browser,restored,url,auth,old.admin,dir,run,rows)
        assert.deepEqual(ledger(dir),finalLedger)
        assert.deepEqual(wallets(dir),finalWallets)
      }
      docker('stop',restored)
    }
    console.log('PASS in-flight and prior charges, new scheduling denied, proxy and export isolation, Spark cascade, hard restart, 0070 rollback and 0071 restore')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
  }
}
main().catch(err=>{console.error(err);process.exitCode=1})
