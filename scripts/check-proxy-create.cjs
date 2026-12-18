// Run the original Vue form against a Docker service and an in-memory HTTP proxy fixture.
// Both share loopback. The fixture answers the two fixed probe URLs without forwarding traffic.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open, importedProxies } = require('./local-proxy-site.cjs')

const collection = '/api/v1/admin/proxies'
const delay = ms => new Promise(resolve => setTimeout(resolve, ms))
const fixture = `
const http = require('node:http')
let pending = []
http.createServer((req,res) => {
  if (req.url === '/count') return res.end(String(pending.length))
  if (req.method === 'POST' && req.url === '/release') {
    for (const finish of pending) finish()
    pending = []
    return res.end()
  }
  res.writeHead(404).end()
}).listen(18805,'127.0.0.1')
const urls = ['http://ip-api.com/json/?lang=zh-CN', 'http://api64.ipify.org/?format=json']
for (const port of [18801,18802,18803]) http.createServer((req,res) => {
  const index = urls.indexOf(req.url)
  if (index < 0) { res.writeHead(404).end(); return }
  if (port === 18802 && index === 0) { res.writeHead(200).end('x'.repeat(1048577)); return }
  if (port === 18801 && !Buffer.from((req.headers['proxy-authorization'] || '').slice(6),'base64').toString().startsWith('sample:reserved%40@:/')) { res.writeHead(407).end(); return }
  const data = index === 0 ? {status:'success',query:'192.0.2.21',region:'RG',regionName:'Fixture Region',city:'Fixture City',countryCode:'XX',country:'Fixture',timezone:'Etc/UTC'} : {ip:'192.0.2.22'}
  const finish = () => res.end(JSON.stringify(data))
  if (port === 18803) pending.push(finish)
  else setTimeout(finish,10)
}).listen(port,'127.0.0.1')
// Accept one SOCKS5 request for the fixed target and answer it locally.
const net = require('node:net')
net.createServer(socket => {
  let phase = 0
  let bytes = Buffer.alloc(0)
  socket.on('error',() => {})
  socket.on('data',chunk => {
    bytes = Buffer.concat([bytes,chunk])
    if (phase === 0 && bytes.length >= 2 + bytes[1]) {
      if (bytes[0] !== 5) return socket.destroy()
      bytes = bytes.subarray(2 + bytes[1])
      socket.write(Buffer.from([5,0]))
      phase = 1
    }
    if (phase === 1 && bytes.length >= 5 && bytes.length >= 7 + bytes[4]) {
      const n = bytes[4]
      if (bytes[1] !== 1 || bytes[3] !== 3 || bytes.subarray(5,5+n).toString() !== 'ip-api.com') return socket.destroy()
      bytes = bytes.subarray(7 + n)
      socket.write(Buffer.from([5,0,0,1,127,0,0,1,0,80]))
      phase = 2
    }
    if (phase === 2 && bytes.includes('\\r\\n\\r\\n')) {
      const payload = '{"status":"success","query":"192.0.2.23"}'
      socket.end('HTTP/1.1 200 OK\\r\\nContent-Length: '+payload.length+'\\r\\nConnection: close\\r\\n\\r\\n'+payload)
      phase = 3
    }
  })
}).listen(18806,'127.0.0.1')
`

async function observed(get, id, status) {
  for (let i = 0; i < 100; i++) {
    const row = (await get(collection)).items.find(p => p.id === id)
    if (row && row.latency_status === status) return row
    await delay(100)
  }
  throw new Error('Timed out waiting for ' + status + ' latency')
}

async function standard(page, width, password) {
  const button = page.getByRole('button', {name:'Create Proxy',exact:true}).first()
  const form = page.locator('#create-proxy-form')
  const field = name => form.locator('label').filter({hasText:new RegExp('^' + name + '$')}).locator('..')
  const name = 'Form ' + width
  let writes = 0
  page.on('request', req => { if (req.method() === 'POST' && new URL(req.url()).pathname === collection) writes++ })
  await button.click()
  await field('Name').locator('input').fill('Discard')
  await page.getByRole('dialog').getByRole('button',{name:'Cancel',exact:true}).click()
  assert.equal(writes,0)
  await button.click()
  assert.equal(await field('Name').locator('input').inputValue(),'')
  await field('Name').locator('input').fill(name)
  await field('Host').locator('input').fill('127.0.0.1')
  await field('Port').locator('input').fill(width === 1280 ? '18801' : '18802')
  if (width === 1280) {
    await form.getByRole('button',{name:'30d',exact:true}).click()
    assert.equal(await form.getByPlaceholder('Custom days, empty = never').inputValue(),'30')
    await form.getByPlaceholder('Optional authentication').first().fill('sample')
    await form.locator('input[type=password]').fill(password)
  } else {
    await field('Expiry fallback').locator('.select-trigger').click()
    await page.locator('.select-dropdown-portal:visible').getByText('Backup proxy',{exact:true}).click()
    await field('Backup proxy').locator('.select-trigger').click()
    await page.locator('.select-dropdown-portal:visible').getByText('Form 1280 (127.0.0.1:18801)',{exact:true}).click()
  }
  const [response] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === collection && r.request().method() === 'POST'),
    page.locator('button[form=create-proxy-form]').click()
  ])
  assert.equal(response.status(),200)
  const {data} = await response.json()
  assert.equal(data.name,name)
  const sent = response.request().postDataJSON()
  assert.equal(sent.expiry_warn_days,7)
  assert.equal(data.expiry_warn_days,7)
  if (width === 1280) {
    assert.ok(Number.isSafeInteger(sent.expires_at))
    assert.equal(Date.parse(data.expires_at)/1000,sent.expires_at)
  } else {
    assert.equal(sent.expires_at,null)
    assert.equal(data.expires_at,null)
  }
  assert.ok(!Object.hasOwn(data,'latency_status'))
  await form.waitFor({state:'hidden'})
  await page.getByText(name,{exact:true}).first().waitFor()
  assert.equal(writes,1)
  return data
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous,'Pass the current and previous local images')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const origin = await site(containers,previous)
    const member = {email:'member@example.test',password:randomUUID()}
    await origin.call('admin/users','POST',member)
    await origin.call('admin/proxies/data','POST',{data:{accounts:[],proxies:[{name:'Migrated',host:'127.0.0.1',port:1,protocol:'http'}]}})
    const before = await importedProxies(origin, 1)
    docker('exec',origin.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',origin.id)
    const shared = ['--volumes-from',origin.id]
    const server = start(containers,image,[...shared,'--add-host','ip-api.com:192.0.2.1','--add-host','api64.ipify.org:192.0.2.2'])
    let base = await address(server)
    const mock = docker('run','-d','--network','container:'+server,'--read-only','--cap-drop=ALL','node:22-bookworm-slim','node','-e',fixture)
    containers.push(mock)
    const jwt = origin.auth.access_token
    const get = path => request(base,path,'GET',jwt)
    assert.deepEqual((await get(collection)).items,before)
    const memberSession = await request(base,'/api/v1/auth/login','POST',null,member)
    await request(base,collection,'POST',memberSession.access_token,{},403)
    const password = 'reserved%40@:/'+randomUUID()
    const created = []
    for (const width of [1280,390]) {
      const denied = await open(browser,base,memberSession,width)
      await denied.waitForURL(u => !u.pathname.startsWith('/admin'))
      await denied.close()
      const page = await open(browser,base,origin.auth,width)
      const row = await standard(page,width,password)
      created.push(row)
      const result = await observed(get,row.id,'success')
      assert.equal(result.ip_address,width === 1280 ? '192.0.2.21' : '192.0.2.22')
      assert.ok(typeof result.latency_ms === 'number')
      if (width === 1280) {
        assert.equal(result.region,'Fixture Region')
        assert.ok(result.password===password)
      } else {
        assert.equal(result.backup_proxy_id,created[0].id)
        assert.ok(!Object.hasOwn(result,'country'))
      }
      const [refreshed] = await Promise.all([
        page.waitForResponse(r => new URL(r.url()).pathname === collection && r.request().method() === 'GET'),
        page.getByTitle('Refresh',{exact:true}).click()
      ])
      const received = (await refreshed.json()).data.items.find(p => p.id===row.id)
      assert.equal(received.latency_status,'success')
      const displayed = page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card').filter({hasText:row.name}).first()
      await displayed.waitFor()
      await page.waitForFunction(({id,name}) => {
        const row = document.querySelector('[data-row-id="'+id+'"]') ||
          [...document.querySelectorAll('.data-table__mobile-card')].find(el => el.textContent.includes(name))
        return row && /\d+\s*ms/.test(row.querySelector('.views-admin-proxies-view__panel-12')?.textContent || '')
      }, {id:row.id,name:row.name}, {timeout:4000}).catch(async () => {
        const cells=await displayed.locator('.views-admin-proxies-view__panel-12').allTextContents()
        throw new Error('Expected measured latency on '+width+'px row; panel text '+JSON.stringify(cells))
      })
      assert.ok(!Object.hasOwn(await get(collection+'/'+row.id),'latency_status'))
      assert.ok(!(await get(collection+'/all')).some(p => Object.hasOwn(p,'latency_status')))
      assert.ok((await get(collection+'/all?with_count=true')).some(p => p.id ===row.id && p.latency_status==='success'))
      await page.close()
    }

    const key = randomUUID()
    const body = {name:'Keyed',host:'127.0.0.1',protocol:'http',port:1,password}
    const keyed = async (base,token) => {
      const response = await fetch(base+collection,{method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'text/plain','Idempotency-Key':key},body:JSON.stringify(body)})
      assert.equal(response.status,200)
      return [(await response.json()).data,response.headers.get('x-idempotency-replayed')]
    }
    const [keyedRow,prior] = await keyed(base,jwt)
    assert.equal(prior,null)
    assert.equal((await observed(get,keyedRow.id,'failed')).latency_ms,undefined)
    const slow = await request(base,collection,'POST',jwt,{...body,name:'Edited during probe',port:18803})
    docker('exec',mock,'node','-e',`
      (async () => {
        for (let n=0;n<40;n++) {
          if (await (await fetch('http://127.0.0.1:18805/count')).text()==='1') return
          await new Promise(r => setTimeout(r,50))
        }
        process.exitCode=1
      })()`)
    await request(base,collection+'/'+slow.id,'PUT',jwt,{port:18804})
    docker('exec',mock,'node','-e',"fetch('http://127.0.0.1:18805/release',{method:'POST'}).then(r=>{if (!r.ok) process.exitCode=1})")
    for (const protocol of ['socks5','socks5h']) {
      const socks = await request(base,collection,'POST',jwt,{name:protocol,host:'127.0.0.1',port:18806,protocol})
      const result = await observed(get,socks.id,'success')
      assert.equal(result.protocol,protocol)
      assert.equal(result.ip_address,'192.0.2.23')
    }
    const edited = (await get(collection)).items.find(p => p.id===slow.id)
    assert.ok(!Object.hasOwn(edited,'latency_status'))
    docker('stop',mock)
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    const [replay,header] = await keyed(base,jwt)
    assert.equal(header,'true')
    assert.equal(replay.id,keyedRow.id)
    assert.equal(replay.password,'***')
    assert.ok((await get(collection+'/'+keyedRow.id)).password===password)
    assert.equal((await get(collection)).total,7)
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    docker('stop',server)
    const keyEnv = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [name,tag] of [['before',previous],['after',image]]) {
      docker('run','--rm','--network','none',...shared,'-e',keyEnv,tag,'restore','/data/'+name+'.sqlite','/data/'+name)
      const restored = start(containers,tag,[...shared,'-e',keyEnv,'-e','EASYAPI_DATA_DIR=/data/'+name])
      const recovered = await address(restored)
      const auth = await request(recovered,'/api/v1/auth/login','POST',null,origin.admin)
      const rows = (await request(recovered,collection,'GET',auth.access_token)).items
      if (name==='before') assert.deepEqual(rows,before)
      else {
        assert.equal(rows.length,7)
        assert.equal(rows.find(p => p.id===created[1].id).backup_proxy_id,created[0].id)
        assert.equal(rows.find(p => p.id===created[0].id).ip_address,'192.0.2.21')
        assert.equal(rows.find(p => p.id===created[0].id).expires_at,created[0].expires_at)
        const [saved,flag] = await keyed(recovered,auth.access_token)
        assert.equal(saved.id,keyedRow.id)
        assert.equal(saved.password,'***')
        assert.equal(flag,'true')
      }
      docker('stop',restored)
    }
    const fresh = start(containers,image)
    const url = await address(fresh)
    const attempts = ['first','second'].map(name => ({email:name+'@example.test',password:randomUUID()}))
    const responses = await Promise.all(attempts.map(admin => fetch(url+'/setup/install',{
      method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({admin})
    })))
    const codes = responses.map(r => r.status)
    assert.deepEqual([...codes].sort(),[200,403])
    const rejected = await responses[codes.indexOf(403)].json()
    assert.equal(rejected.message,'Setup is not allowed: system is already installed')
    docker('restart',fresh)
    const restarted = await address(fresh)
    const winner = attempts[codes.indexOf(200)]
    await request(restarted,'/api/v1/auth/login','POST',null,winner)
    await request(restarted,'/setup/install','POST',null,{admin:attempts[codes.indexOf(403)]},403)
    console.log('PASS desktop/mobile standard creation and cancel, backup choice, authorization, async geo, size-limited fallback, remote DNS for both SOCKS labels, stale probe, replay after kill, both snapshot restores, concurrent installation and restart')
  } finally {
    try { await browser.close() } finally { for (const id of containers.reverse()) docker('rm','-f','-v',id) }
  }
}
main().catch(e => {
  console.error('FAIL proxy create', e.name, e.stack?.match(/check-proxy-create.cjs:(\d+)/)?.[1])
  process.exitCode = 1
})
