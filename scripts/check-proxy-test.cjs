// The local proxy fixtures answer only the two fixed probe URLs. They never forward requests.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const execFile = require('node:util').promisify(require('node:child_process').execFile)
const { chromium } = require('playwright')
const { docker, address, request, site, start, open, importedProxies } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/proxies'
const testPath = id => root + '/' + id + '/test'
const fixture = `
const http = require('node:http')
let held = false
const pending = new Set()
for (const port of [18901,18902,18903]) http.createServer((req,res)=>{
  const geo = req.url === 'http://ip-api.com/json/?lang=zh-CN'
  const fallback = req.url === 'http://api64.ipify.org/?format=json'
  if (!geo && !fallback) return res.writeHead(400).end()
  if (port===18902) return res.writeHead(407).end('untrusted body')
  const finish = () => res.end(JSON.stringify(geo
    ? {status:'success',query:'192.0.2.79',region:'old',regionName:'Local',countryCode:'XX',timezone:'Etc/UTC'}
    : {ip:'192.0.2.79'}))
  if (held && port===18903) {
    pending.add(finish)
    res.on('close',()=>pending.delete(finish))
  } else setTimeout(finish,30)
}).listen(port,'127.0.0.1')
http.createServer((req,res)=>{
  if (req.url === '/hold') held = true
  if (req.url === '/release') {
    held = false
    for (const finish of pending) finish()
    pending.clear()
  }
  res.end(String(pending.size))
}).listen(18904,'127.0.0.1')`

async function search(page,term) {
  await Promise.all([
    page.waitForResponse(r=>{
      const url=new URL(r.url())
      return url.pathname===root && url.searchParams.get('search')===term
    }),
    page.getByPlaceholder('Search proxies...').fill(term)
  ])
}

async function usePage(page,width,ids) {
  const toolbar=page.getByTitle('Test Connection',{exact:true})
  const row=name=>page.locator(width===1280?'tbody tr':'.data-table__mobile-card')
    .filter({has:page.getByText(name,{exact:true})})
  const paths=[]
  page.on('request',r=>{
    const url=new URL(r.url())
    if (url.pathname.startsWith(root+'/') && url.pathname.endsWith('/test')) paths.push(url.pathname)
  })
  await search(page,'Site test')
  for (const [name,healthy] of [['Site test good',true],['Site test bad',false]]) {
    const target=row(name)
    const [res]=await Promise.all([
      page.waitForResponse(r=>new URL(r.url()).pathname===testPath(ids[name])),
      target.locator('.views-admin-proxies-view__action-5').click()
    ])
    assert.equal(res.status(),200)
    const {data}=await res.json()
    assert.equal(data.success,healthy)
    if (healthy) {
      assert.equal(data.timezone,'Etc/UTC')
      assert.equal(data.region,'Local')
      assert.equal(data.ip_address,'192.0.2.79')
      assert.ok(data.latency_ms>0)
      await target.getByText(data.latency_ms+'ms',{exact:true}).waitFor()
    } else {
      assert.deepEqual(data,{success:false,message:'all probe URLs failed, last error: request failed with status: 407'})
      await target.getByTitle(data.message,{exact:true}).waitFor()
    }
    await page.getByText(healthy ? 'Proxy is working! Latency: '+data.latency_ms+'ms' : data.message,{exact:true}).first().waitFor()
  }
  const selected=row('Site test bad').getByRole('checkbox')
  await selected.check()
  paths.length=0
  const batch=async()=>{
    await Promise.all([page.waitForResponse(r=>{
      const u=new URL(r.url())
      return u.pathname===root && r.request().method()==='GET' && u.searchParams.get('page_size')!=='200'
    }),toolbar.click()])
  }
  await batch()
  assert.deepEqual(paths,[testPath(ids['Site test bad'])])
  await selected.uncheck()
  paths.length=0
  await batch()
  assert.deepEqual(paths.sort(),[testPath(ids['Site test good']),testPath(ids['Site test bad'])].sort())
  await search(page,'nothing-matches')
  paths.length=0
  await toolbar.click()
  await page.getByText('No proxies available for testing',{exact:true}).first().waitFor()
  assert.equal(paths.length,0)
  if (width===1280) {
    await search(page,'Paged sample')
    const pages=[]
    page.on('request',r=>{
      const u=new URL(r.url())
      if (u.pathname===root && u.searchParams.get('search')==='Paged sample' && u.searchParams.get('page_size')==='200') {
        pages.push(u.searchParams.get('page'))
      }
    })
    await batch()
    assert.deepEqual(pages,['1','2'])
    assert.equal(paths.length,201)
    assert.equal(new Set(paths).size,201)
  }
}

function signal(mock,action) {
  return docker('exec',mock,'node','-e',`fetch("http://127.0.0.1:18904/${action}").then(r=>r.text()).then(n=>console.log(n))`)
}
async function waitPending(mock,count) {
  await execFile('docker',['exec',mock,'node','-e',`(async()=>{
    for (let i=0;i<70;i++) {
      if (+(await (await fetch('http://127.0.0.1:18904/count')).text())===${count}) return
      await new Promise(r=>setTimeout(r,50))
    }
    process.exitCode=1
  })()`])
}

async function main() {
  const [, , image,previous]=process.argv
  assert.ok(image && previous)
  const containers=[]
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const origin=await site(containers,previous)
    const member={email:'test-reader@example.test',password:randomUUID()}
    await origin.call('admin/users','POST',member)
    const input=[
      {name:'Site test good',port:18901,status:'inactive'},
      {name:'Site test bad',port:18902},
      {name:'Slow',port:18903,username:' padded ',password:randomUUID()},
      ...Array.from({length:201},(_,i)=>({name:'Paged sample '+i,port:i+1,host:'invalid/path'}))
    ].map(r=>({protocol:'http',host:'127.0.0.1',...r}))
    assert.equal((await origin.call('admin/proxies/data','POST',{data:{accounts:[],proxies:input}})).proxy_created,204)
    const before = await importedProxies(origin, 2, '?search=Site%20test')
    assert.ok(before.every(row => row.latency_status === 'failed'))
    const ids=Object.fromEntries((await origin.call('admin/proxies?page_size=1000','GET')).items.map(r=>[r.name,r.id]))
    docker('exec',origin.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',origin.id)
    const volume=['--volumes-from',origin.id]
    const next=start(containers,image,[...volume,'--add-host','ip-api.com:192.0.2.1','--add-host','api64.ipify.org:192.0.2.2'])
    let base=await address(next)
    const mock=docker('run','-d','--network','container:'+next,'--read-only','--cap-drop=ALL','node:22-bookworm-slim','node','-e',fixture)
    containers.push(mock)
    const ordinary=await request(base,'/api/v1/auth/login','POST',null,member)
    const token=origin.auth.access_token
    for (const width of [1280,390]) {
      const denied=await open(browser,base,ordinary,width)
      await denied.waitForURL(u=>!u.pathname.startsWith('/admin'))
      await denied.close()
      await request(base,testPath(ids['Site test good']),'POST',ordinary.access_token,{},403)
      const page=await open(browser,base,origin.auth,width)
      await usePage(page,width,ids)
      await page.close()
    }

    const slow=testPath(ids.Slow)
    const slowRow=async()=> (await request(base,root+'?search=Slow','GET',token)).items[0]
    assert.equal((await request(base,slow,'POST',token)).success,true)
    assert.equal((await slowRow()).latency_status,'success')
    signal(mock,'hold')
    const pending=request(base,slow,'POST',token)
    await waitPending(mock,1)
    await request(base,root+'/'+ids.Slow,'PUT',token,{username:'padded'})
    assert.ok(!Object.hasOwn(await slowRow(),'latency_status'))
    signal(mock,'release')
    assert.equal((await pending).success,true)
    assert.ok(!Object.hasOwn(await slowRow(),'latency_status'))

    const second=await request(base,'/api/v1/auth/login','POST',null,origin.admin)
    signal(mock,'hold')
    const revoked=request(base,slow,'POST',second.access_token,{},403)
    await waitPending(mock,1)
    await request(base,'/api/v1/auth/logout','POST',null,{refresh_token:second.refresh_token})
    signal(mock,'release')
    await revoked
    assert.ok(!Object.hasOwn(await slowRow(),'latency_status'))

    signal(mock,'hold')
    const cancel=new AbortController()
    const aborted=fetch(base+slow,{method:'POST',headers:{Authorization:'Bearer '+token},signal:cancel.signal}).catch(e=>e.name)
    await waitPending(mock,1)
    cancel.abort()
    assert.equal(await aborted,'AbortError')
    await waitPending(mock,0)
    signal(mock,'release')
    assert.ok(!Object.hasOwn(await slowRow(),'latency_status'))

    const writer=docker('run','-d','--network','none',...volume,'--read-only','--cap-drop=ALL','--user','10001:10001',
      'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',`
        const db=new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite')
        db.exec('BEGIN IMMEDIATE')
        console.log('locked')
        setInterval(()=>{},60000)`)
    containers.push(writer)
    for (let n=0;n<60 && !docker('logs',writer).includes('locked');n++) await new Promise(r=>setTimeout(r,100))
    assert.ok(docker('logs',writer).includes('locked'))
    try {
      assert.equal((await request(base,slow,'POST',token)).success,true)
      assert.ok(!Object.hasOwn(await slowRow(),'latency_status'))
    } finally {
      docker('kill',writer)
    }
    assert.equal((await request(base,slow,'POST',token)).success,true)
    assert.equal((await slowRow()).latency_status,'success')

    const list=async(url,jwt)=> (await request(url,root+'?search=Site%20test','GET',jwt)).items
    const measured=await list(base,token)
    assert.equal(measured.find(r=>r.name==='Site test good').latency_status,'success')
    assert.equal(measured.find(r=>r.name==='Site test bad').latency_status,'failed')
    docker('stop',mock)
    docker('kill','--signal=KILL',next)
    docker('start',next)
    base=await address(next)
    assert.deepEqual(await list(base,token),measured)
    docker('exec',next,'easyapi','backup','/data/after.sqlite')
    docker('stop',next)
    for (const [backup,dest,tag] of [['before','old',previous],['after','new',image],['after','rollback',previous]]) {
      const key='EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
      docker('run','--rm','--network','none',...volume,'-e',key,tag,'restore','/data/'+backup+'.sqlite','/data/'+dest)
      const id=start(containers,tag,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+dest])
      const url=await address(id)
      const auth=await request(url,'/api/v1/auth/login','POST',null,origin.admin)
      const saved=await list(url,auth.access_token)
      if (backup==='after') assert.deepEqual(saved,measured)
      else {
        assert.equal(saved.length,2)
        assert.deepEqual(saved,before)
      }
      docker('stop',id)
    }
    console.log('PASS manual success/failure, selected, filtered, empty and 201 rows across pages, 1280/390px, roles, edit/revoke/cancel during probe, SQLite writer lock, restart and both-version restore')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(e => {
  console.error('FAIL proxy test', e.name, e.stack?.match(/check-proxy-test.cjs:(\d+)/)?.[1])
  process.exitCode = 1
})
