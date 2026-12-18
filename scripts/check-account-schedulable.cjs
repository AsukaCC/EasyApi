// Browser and gateway exercise on an isolated local Docker volume.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, address, open, request, site, start } = require('./local-proxy-site.cjs')

const nodeImage = 'node:22-bookworm-slim'
const origin = 'http://127.0.0.1:19093'
const prefix = '/api/v1/admin/accounts/'

function serve() {
  const http = require('node:http')
  http.createServer(async (req, res) => {
    if (req.url !== '/v1/messages/count_tokens?beta=true' || req.method !== 'POST') {
      res.writeHead(404).end()
      return
    }
    let body = ''
    for await (const part of req) body += part
    const { model } = JSON.parse(body)
    const tokens = { upstreamA: 11, upstreamB: 22 }[model]
    if (!tokens) { res.writeHead(400).end(); return }
    console.log(model)
    res.writeHead(200, {'content-type':'application/json'}).end(JSON.stringify({input_tokens:tokens}))
  }).listen(19093, '127.0.0.1', () => console.log('ready'))
}

async function toggleFromPage(browser, base, auth, width, row, expected, failEvent) {
  const page = await open(browser,base,auth,width)
  try {
    await page.goto(base+'/admin/accounts')
    const entry = page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr')
      .filter({has:page.getByText(row.name,{exact:true})})
    const button = entry.locator('.account-schedule-toggle')
    await button.waitFor()
    assert.equal(await button.getAttribute('aria-pressed'),String(!expected))
    const path = prefix+row.id+'/schedulable'
    const reply = () => page.waitForResponse(r => new URL(r.url()).pathname === path && r.request().method() === 'POST')
    if (failEvent) {
      failEvent(true)
      try {
        const [denied] = await Promise.all([reply(),button.click()])
        assert.equal(denied.status(),503)
        await page.getByText('Failed to toggle scheduling status',{exact:true}).first().waitFor()
        assert.equal(await button.getAttribute('aria-pressed'),String(!expected))
      } finally { failEvent(false) }
    }
    let release
    const pending = new Promise(resolve => { release = resolve })
    await page.route('**'+path, async route => { await pending; await route.continue() }, {times:1})
    const done = reply()
    try {
      await button.click()
      await entry.locator('.account-schedule-toggle[aria-busy="true"]:disabled').waitFor()
    } finally { release() }
    const changed = await done
    assert.equal(changed.status(),200)
    const data = (await changed.json()).data
    assert.equal(data.id,row.id)
    assert.equal(data.schedulable,expected)
    await entry.locator('.account-schedule-toggle[aria-busy="false"][aria-pressed="'+expected+'"]').waitFor()
    await page.reload()
    await entry.getByRole('button',{name:expected ? 'Scheduling enabled' : 'Scheduling disabled',exact:true}).waitFor()
  } finally { await page.close() }
}

async function main() {
  const [image,previous] = process.argv.slice(2)
  assert.ok(image && previous,'Pass current and previous local images')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers,previous)
    const user = {email:'member@example.test',password:randomUUID()}
    await old.call('admin/users','POST',{...user,balance:1,balance_type:'recharge'})
    await old.call('admin/settings','PUT',{allow_ungrouped_key_scheduling:true})
    const member = await request(old.base,'/api/v1/auth/login','POST',null,user)
    const personal = await request(old.base,'/api/v1/keys','POST',member.access_token,{name:'fixture'})
    const accounts = ['A','B'].map((name,i) => ({name,priority:i+1,platform:'anthropic',type:'apikey',
      credentials:{api_key:randomUUID(),base_url:origin,model_mapping:{'claude-test':'upstream'+name}}}))
    assert.equal((await old.call('admin/accounts/data','POST',{data:{accounts,proxies:[]}})).account_created,2)
    const [a,b] = (await old.call('admin/accounts','GET')).items
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const shared = ['--volumes-from',old.id]
    const server = start(containers,image,[...shared,'-e','EASYAPI_ANTHROPIC_ORIGIN='+origin])
    let base = await address(server)
    const side = docker('run','-d','--read-only','--cap-drop=ALL','--network','container:'+server,nodeImage,'node','-e','('+serve.toString()+')()')
    containers.push(side)
    for (let i=0; i<100 && !docker('logs',side).includes('ready'); i++) await new Promise(ok => setTimeout(ok,100))
    assert.equal(docker('logs',side),'ready')
    const count = async (status,tokens) => {
      const r = await fetch(base+'/v1/messages/count_tokens',{method:'POST',headers:{'x-api-key':personal.key,'content-type':'application/json'},
        body:JSON.stringify({model:'claude-test',messages:[{role:'user',content:'fixture'}]}),signal:AbortSignal.timeout(10000)})
      assert.equal(r.status,status)
      if (status === 200) assert.deepEqual(await r.json(),{input_tokens:tokens})
    }
    const failEvent = fail => docker('run','--rm','--network','none',...shared,'--user','10001:10001',nodeImage,'node','--disable-warning=ExperimentalWarning',
      '-e',"new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite').exec(process.argv[1])",fail
        ? "CREATE TRIGGER refuse_event BEFORE INSERT ON account_scheduler_events BEGIN SELECT RAISE(ABORT,'fixture'); END" : "DROP TRIGGER refuse_event")
    await request(base,prefix+a.id+'/schedulable','POST',member.access_token,{schedulable:false},403)
    for (const width of [1280,390]) {
      const page = await open(browser,base,member,width)
      await page.goto(base+'/admin/accounts')
      await page.waitForURL(url => !url.pathname.startsWith('/admin'))
      await page.close()
    }
    await count(200,11)
    await toggleFromPage(browser,base,old.auth,1280,a,false,failEvent)
    await count(200,22)
    await toggleFromPage(browser,base,old.auth,390,b,false)
    await count(503)
    await toggleFromPage(browser,base,old.auth,390,a,true)
    await count(200,11)
    assert.deepEqual(docker('logs',side).split(/\r?\n/),['ready','upstreamA','upstreamB','upstreamA'])
    console.log('PASS original 1280/390 toggle, busy state, real 503 toast/rollback, role boundaries and loopback A/B/no candidate/A')
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    const read = (target,jwt,id) => request(target,prefix+id,'GET',jwt)
    assert.equal((await read(base,old.auth.access_token,b.id)).schedulable,false)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [snapshot,tag] of [['before',previous],['after',previous],['after',image]]) {
      const dest = '/data/restore-'+(tag===previous?'previous':'current')+'-'+snapshot
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+snapshot+'.sqlite',dest)
      const id = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR='+dest])
      const target = await address(id)
      const fresh = await request(target,'/api/v1/auth/login','POST',null,old.admin)
      assert.equal((await read(target,fresh.access_token,a.id)).schedulable,true)
      assert.equal((await read(target,fresh.access_token,b.id)).schedulable,snapshot==='before')
      docker('stop',id)
    }
    console.log('PASS SIGKILL restart, schema 0069 snapshots opened by current and previous images')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
  }
}
main().catch(e => {console.error(e.message);process.exitCode=1})
