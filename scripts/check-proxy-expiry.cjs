// Run against two local EasyApi images. All fixtures live on a disposable volume.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { spawnSync } = require('node:child_process')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open } = require('./local-proxy-site.cjs')

const prefix = '/api/v1/admin/'
async function until(read, condition, milliseconds) {
  const end = Date.now() + milliseconds
  do {
    const data = await read()
    if (condition(data)) return data
    await new Promise(resolve => setTimeout(resolve, 250))
  } while (Date.now() < end)
  throw new Error('Timed out waiting for proxy expiry')
}

async function restoreInPage(browser, base, auth, width, id) {
  const page = await open(browser, base, auth, width)
  try {
    const listRow = name => page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr')
      .filter({has:page.getByText(name,{exact:true})})
    await listRow('Primary').getByText('Expired',{exact:true}).first().waitFor()
    await listRow('Reserve').locator('.views-admin-proxies-view__action-4').click()
    const linked = page.getByRole('dialog')
    await linked.getByText('Chain',{exact:true}).waitFor()
    await linked.getByText('UI '+width,{exact:true}).waitFor()
    await linked.getByRole('button',{name:/^(close|关闭)$/i}).last().click()
    await page.goto(base + '/admin/accounts')
    const tools = page.locator('button.views-admin-accounts-view__action[aria-expanded]')
    await tools.click()
    await page.locator('.dropdown--portal button').filter({hasText:/^Proxy$/}).click()
    await tools.click()
    const row = page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr')
      .filter({has:page.getByText('UI '+width,{exact:true})})
    await row.getByText('Reserve',{exact:true}).waitFor()
    await row.locator('.status-text--neutral').filter({hasText:/^\d+d left$/}).waitFor()
    const badge = row.getByText('Fallback',{exact:true})
    assert.match(await badge.getAttribute('title'),/Primary/)
    const button = row.getByRole('button',{name:'Revert proxy'})
    const [reply] = await Promise.all([
      page.waitForResponse(r => new URL(r.url()).pathname === prefix+'accounts/'+id+'/revert-proxy-fallback'),
      button.click()
    ])
    assert.equal(reply.status(),200)
    await row.getByText('Primary',{exact:true}).waitFor()
    await button.waitFor({state:'detached'})
  } finally { await page.close() }
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous, 'Pass the current image and the schema-0068 image')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers,previous)
    const member = {email:'member@example.test',password:randomUUID()}
    await old.call('admin/users','POST',member)
    const names = ['Reserve','Primary','Direct','Hold','Disabled']
    const proxies = names.map((name,i) => ({name,host:'127.0.0.1',port:2230+i,protocol:'http',
      expiry_warn_days:4, expires_at:name === 'Reserve' ? 2000000000 : 1,
      status:name === 'Disabled' ? 'inactive':'active',
      fallback_mode:({Primary:'proxy',Direct:'direct',Disabled:'direct',Reserve:'direct'})[name] || 'none',
      ...(name === 'Primary' ? {backup_proxy_name:'Reserve'} : {})}))
    const bindings = {'UI 1280':'Primary','UI 390':'Primary','Chain':'Primary','Direct account':'Direct',
      'Kept account':'Hold','Disabled account':'Disabled'}
    const accounts = Object.entries(bindings).map(([name,source]) => ({
      name,platform:'openai',type:'apikey',credentials:{api_key:randomUUID()},
      proxy_key:'http|127.0.0.1|'+proxies.find(p => p.name === source).port+'||'}))
    const receipt = await old.call('admin/accounts/data','POST',{data:{accounts,proxies}})
    assert.equal(receipt.proxy_created,5)
    assert.equal(receipt.account_created,6)
    const ids = async kind => Object.fromEntries((await old.call('admin/'+kind,'GET')).items.map(r => [r.name,r.id]))
    const p = await ids('proxies'), a = await ids('accounts')
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const shared = ['--volumes-from',old.id]
    const inspect = (sql, write=false) => {
      const code = "const {DatabaseSync}=require('node:sqlite');const db=new DatabaseSync('/data/easyapi.sqlite');db.exec('PRAGMA busy_timeout=5000');" +
        (write ? "db.exec(process.argv[1])" : "console.log(JSON.stringify(db.prepare(process.argv[1]).all()))")
      const raw = docker('run','--rm','--network','none',...shared,'--read-only','--user','10001:10001',
        'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',code,sql)
      return write ? undefined : JSON.parse(raw)
    }
    // Capture only post-upgrade publications, independently of their time in the queue.
    inspect("CREATE TABLE fixture_proxy_events(event_type TEXT,payload TEXT); CREATE TRIGGER capture_proxy_event AFTER INSERT ON account_scheduler_events BEGIN INSERT INTO fixture_proxy_events VALUES(NEW.event_type,NEW.payload); END",true)
    const server = start(containers,image,shared)
    let base = await address(server)
    const token = old.auth.access_token
    const call = (path,method='GET',body) => request(base,prefix+path,method,token,body)
    const row = name => call('accounts/'+a[name])
    await until(() => row('Chain'),r => r.proxy_id === p.Reserve,12000)
    assert.equal((await row('Chain')).proxy_fallback_origin_name,'Primary')
    const direct = await row('Direct account')
    assert.equal(direct.proxy_id,null)
    assert.equal(direct.proxy_fallback_origin_id,p.Direct)
    for (const [account,proxy,status] of [['Kept account','Hold','expired'],['Disabled account','Disabled','inactive']]) {
      const kept = await row(account)
      assert.equal(kept.proxy_id,p[proxy])
      assert.equal(kept.proxy.status,status)
      assert.equal(kept.proxy_fallback_origin_id,null)
      assert.equal(Object.hasOwn(kept,'proxy_fallback_origin_name'),false)
    }
    const events = () => inspect('SELECT event_type,payload FROM fixture_proxy_events ORDER BY rowid')
    const moved = ['UI 1280','UI 390','Chain','Direct account'].map(name => a[name]).sort()
    assert.deepEqual(events().map(e => JSON.parse(e.payload)),[{account_ids:moved}])
    const ordinary = await request(base,'/api/v1/auth/login','POST',null,member)
    await request(base,prefix+'accounts/'+a.Chain+'/revert-proxy-fallback','POST',ordinary.access_token,{},403)
    for (const width of [1280,390]) {
      const denied = await open(browser,base,ordinary,width)
      await denied.goto(base+'/admin/accounts')
      await denied.waitForURL(url => !url.pathname.startsWith('/admin'))
      await denied.close()
      const id = a['UI '+width]
      await restoreInPage(browser,base,old.auth,width,id)
      const current = await row('UI '+width)
      assert.equal(current.proxy_fallback_origin_id,null)
      assert.equal(current.proxy_id,p.Primary)
      await request(base,prefix+'accounts/'+id+'/revert-proxy-fallback','POST',token,{},400)
    }
    console.log('PASS startup expiry, original desktop/mobile proxy column and restore button, direct fallback, kept bindings and roles')
    inspect("CREATE TRIGGER fail_publish BEFORE INSERT ON account_scheduler_events WHEN NEW.event_type='account_bulk_changed' BEGIN SELECT RAISE(ABORT,'fixture'); END",true)
    await call('proxies/'+p.Reserve,'PUT',{expires_at:1})
    const twice = await until(() => row('Chain'),r => r.proxy_id === null,75000)
    assert.equal(twice.proxy_fallback_origin_id,p.Primary)
    assert.deepEqual(inspect('SELECT account_id FROM proxy_expiry_notifications'),[{account_id:a.Chain}])
    assert.equal(events().length,3)
    docker('kill','--signal=KILL',server)
    inspect('DROP TRIGGER fail_publish',true)
    docker('start',server)
    base = await address(server)
    await until(async () => events(),e => e.length === 4,10000)
    assert.deepEqual(JSON.parse(events()[3].payload),{account_ids:[a.Chain]})
    assert.deepEqual(inspect('SELECT account_id FROM proxy_expiry_notifications'),[])
    docker('restart',server)
    base = await address(server)
    assert.equal(events().length,4)
    assert.equal((await row('Chain')).proxy_fallback_origin_id,p.Primary)
    inspect('DROP TRIGGER capture_proxy_event; DROP TABLE fixture_proxy_events',true)
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    const mismatch = spawnSync('docker',['run','--rm','--network','none',...shared,'-e',key,previous,'restore','/data/after.sqlite','/data/incompatible'],{encoding:'utf8'})
    assert.equal(mismatch.status,1)
    assert.match(mismatch.stderr,/snapshot schema is newer/)
    for (const [snapshot,tag] of [['before',previous],['after',image]]) {
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+snapshot+'.sqlite','/data/'+snapshot)
      const restored = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+snapshot])
      const target = await address(restored)
      const fresh = await request(target,'/api/v1/auth/login','POST',null,old.admin)
      const path = prefix+'accounts/'+a.Chain
      const current = await request(target,path,'GET',fresh.access_token)
      assert.equal(current.proxy_id,snapshot==='before' ? p.Primary : null)
      if (snapshot==='after') {
        assert.equal(current.proxy_fallback_origin_id,p.Primary)
        assert.equal((await request(target,path+'/revert-proxy-fallback','POST',fresh.access_token,{})).message,'reverted')
        assert.equal((await request(target,path,'GET',fresh.access_token)).proxy_id,p.Primary)
      }
    }
    console.log('PASS real minute tick, repeated expiry, SIGKILL with pending notification, restart deduplication, 0069 restore and 0068 rollback')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
  }
}
main().catch(err => { console.error(err.message); process.exitCode=1 })
