// A loopback-only TLS fixture serves the three fixed diagnostics. No connection is forwarded.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/proxies'
const quality = id => root + '/' + id + '/quality-check'
const targets = ['api.openai.com', 'api.anthropic.com', 'api.x.ai']
const ports = { Healthy:18301, Mixed:18302, Offline:18303, Slow:18304 }
const list = async (base,token) => (await request(base,root+'?page_size=1000','GET',token)).items
const delay = ms => new Promise(resolve=>setTimeout(resolve,ms))
function certificates(dir) {
  const openssl = (...args) => execFileSync('openssl',args,{cwd:dir,stdio:'ignore'})
  openssl('req','-x509','-newkey','rsa:2048','-nodes','-sha256','-subj','/CN=EasyApi temporary test CA',
    '-days','1','-keyout','ca.key','-out','ca.pem','-addext','basicConstraints=critical,CA:TRUE')
  openssl('req','-new','-newkey','rsa:2048','-nodes','-subj','/CN=Loopback fixture','-keyout','leaf.key','-out','leaf.csr')
  fs.writeFileSync(path.join(dir,'leaf.ext'),'basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName='+targets.map(n=>'DNS:'+n).join(',')+'\n')
  openssl('x509','-req','-in','leaf.csr','-CA','ca.pem','-CAkey','ca.key','-CAcreateserial','-days','1','-sha256','-extfile','leaf.ext','-out','leaf.crt')
  fs.writeFileSync(path.join(dir,'leaf.ext'),'basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:wrong.example.test\n')
  openssl('x509','-req','-in','leaf.csr','-CA','ca.pem','-CAkey','ca.key','-CAserial','ca.srl','-days','1','-sha256','-extfile','leaf.ext','-out','wrong.crt')
  fs.unlinkSync(path.join(dir,'ca.key'))
  fs.chmodSync(path.join(dir,'ca.pem'),0o644)
}

// Serialized into an isolated node sidecar so private key material stays out of command arguments.
function serve() {
  const http = require('node:http')
  const https = require('node:https')
  const fs = require('node:fs')
  const creds = {key:fs.readFileSync('/fixtures/leaf.key'),cert:fs.readFileSync('/fixtures/leaf.crt')}
  const createContext = require('node:tls').createSecureContext
  const goodCert = createContext(creds)
  const wrongCert = createContext({key:creds.key,cert:fs.readFileSync('/fixtures/wrong.crt')})
  const routes = new Map([['api.openai.com','/v1/models'],['api.anthropic.com','/v1/messages'],['api.x.ai','/v1/models']])
  let mode = 'normal'
  const pending = new Set()
  for (const port of [18301,18302,18303,18304,18305]) {
    const tls = https.createServer({...creds,SNICallback:(name,cb)=>cb(null,
      mode==='badcert' && name==='api.anthropic.com' ? wrongCert : goodCert)},(req,res)=>{
      const host = req.headers.host
      if (routes.get(host)!==req.url || req.socket.servername!==host || req.method!=='GET' ||
          req.headers.authorization || req.headers['proxy-authorization'] ||
          req.headers.accept!=='application/json,text/html,*/*') return res.writeHead(400).end()
      if (port===18304 && host==='api.openai.com' && ['hold','body'].includes(mode)) {
        if (mode==='body') {res.writeHead(401);res.write('partial')}
        const release = () => {if (!res.headersSent) res.writeHead(401); res.end()}
        pending.add(release)
        res.on('close',()=>pending.delete(release))
        return
      }
      if (port===18302 && mode==='warn' && host==='api.openai.com') return res.writeHead(429).end()
      if (port===18302 && mode==='boundary') {
        if (host==='api.openai.com') return res.writeHead(429).end('x'.repeat(4096)+'Just a moment')
        if (host==='api.anthropic.com') return res.writeHead(404).end()
        return res.writeHead(403,{'cf-mitigated':'challenge'}).end('x'.repeat(8192)+'cf-ray: too-late')
      }
      if (port===18302 && mode==='normal') {
        if (host==='api.openai.com') return res.writeHead(429).end()
        if (host==='api.anthropic.com') return res.writeHead(403,{'content-type':'text/html'}).end("<html>Just a moment<script>cRay: 'case-81'</script>")
        return res.writeHead(200).end('unexpected response must stay private')
      }
      res.writeHead(host==='api.anthropic.com' ? 405 : 401).end()
    })
    const proxy = http.createServer((req,res)=>{
      if (req.url!=='http://ip-api.com/json/?lang=zh-CN' && req.url!=='http://api64.ipify.org/?format=json') return res.writeHead(400).end()
      if (port===18303) return res.writeHead(407).end()
      setTimeout(()=>res.end(JSON.stringify({status:'success',query:'192.0.2.81',country:'Fixture',countryCode:'XX',timezone:'Etc/UTC'})),5)
    })
    proxy.on('connect',(req,socket,head)=>{
      const name=req.url.split(':')[0]
      if (!routes.has(name)||req.url!==name+':443') return socket.destroy()
      socket.write('HTTP/1.1 200 Connection Established\r\n\r\n')
      if (head.length) socket.unshift(head)
      tls.emit('connection',socket)
    })
    proxy.listen(port,'127.0.0.1')
  }
  http.createServer((req,res)=>{
    const action=req.url.slice(1)
    if (['hold','body','clear','warn','boundary','badcert','normal'].includes(action)) mode=action
    if (action==='release') {
      mode='normal'
      for (const fn of pending) fn()
      pending.clear()
    }
    res.end(String(pending.size))
  }).listen(18306,'127.0.0.1')
}
function control(mock,action) {
  return Number(docker('exec',mock,'node','-e',
    'fetch("http://127.0.0.1:18306/"+process.argv[1]).then(r=>r.text()).then(console.log)',action))
}
async function pending(mock,count) {
  const deadline=Date.now()+6000
  while (Date.now()<deadline) {
    if (control(mock,'count')===count) return
    await delay(50)
  }
  throw Error('Unexpected number of pending fixture requests')
}
async function search(page,text) {
  await Promise.all([
    page.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===root&&u.searchParams.get('search')===text}),
    page.getByPlaceholder('Search proxies...').fill(text)
  ])
}
async function exercisePage(page,width,ids) {
  const row = name=>page.locator(width===1280?'tbody tr':'.data-table__mobile-card').filter({has:page.getByText(name,{exact:true})})
  const toolbar = page.getByTitle('Batch Quality Check',{exact:true})
  const calls=[]
  const pages=[]
  page.on('request',req=>{
    const u=new URL(req.url())
    if (u.pathname.endsWith('/quality-check')) calls.push(u.pathname)
    if (u.pathname===root && u.searchParams.get('page_size')==='200') pages.push(u.searchParams.get('page'))
  })
  await search(page,'UI quality')
  for (const [label,score,grade,states] of [
    ['Healthy',100,'A',['pass','pass','pass','pass']],
    ['Mixed',38,'F',['pass','warn','challenge','fail']],
    ['Offline',78,'B',['fail']]
  ]) {
    const name='UI quality '+label
    const [res]=await Promise.all([
      page.waitForResponse(r=>new URL(r.url()).pathname===quality(ids[name])),
      row(name).locator('.views-admin-proxies-view__action-6').click()
    ])
    assert.equal(res.status(),200)
    const report=(await res.json()).data
    assert.equal(report.proxy_id,ids[name])
    assert.equal(report.score,score)
    assert.equal(report.grade,grade)
    assert.deepEqual(report.items.map(i=>i.status),states)
    assert.deepEqual(report.items.map(i=>i.target), states.length===1?['base_connectivity']:['base_connectivity','openai','anthropic','grok'])
    if (label==='Mixed') assert.equal(report.items[2].cf_ray,'case-81')
    const panel=page.locator('.views-admin-proxies-view__panel-22')
    await panel.getByText(report.summary,{exact:true}).waitFor()
    await panel.getByText('Grade '+grade,{exact:true}).waitFor()
    assert.equal(await panel.locator('tbody tr').count(),states.length)
    await page.getByRole('dialog').getByRole('button',{name:'Close',exact:true}).last().click()
    await row(name).getByText('Quality '+grade+'/'+score,{exact:true}).waitFor()
  }
  async function batch() {
    await Promise.all([page.waitForResponse(r=>{const u=new URL(r.url());return u.pathname===root && u.searchParams.get('page_size')!=='200'}),toolbar.click()])
  }
  await row('UI quality Mixed').getByRole('checkbox').check()
  calls.length=0
  await batch()
  assert.deepEqual(calls,[quality(ids['UI quality Mixed'])])
  await row('UI quality Mixed').getByRole('checkbox').uncheck()
  calls.length=0
  await batch()
  assert.deepEqual(calls.sort(),['Healthy','Mixed','Offline'].map(n=>quality(ids['UI quality '+n])).sort())
  await page.getByText('Batch quality check completed for 3 proxies: healthy 1, warn 0, challenge 1, abnormal 1',{exact:true}).waitFor()
  await search(page,'no matching rows')
  calls.length=0
  await toolbar.click()
  await page.getByText('No proxies available for quality check',{exact:true}).waitFor()
  assert.equal(calls.length,0)
  if (width===1280) {
    await search(page,'Across pages')
    pages.length=0
    await batch()
    assert.deepEqual(pages,['1','2'])
    assert.equal(calls.length,201)
    assert.equal(new Set(calls).size,201)
  }
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous)
  const dir=fs.mkdtempSync(path.join(os.tmpdir(),'easyapi-quality-'))
  const containers=[]
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    certificates(dir)
    const origin=await site(containers,previous)
    const member={email:'member@example.test',password:randomUUID()}
    await origin.call('admin/users','POST',member)
    const files=Object.entries(ports).map(([label,port])=>({
      name:label==='Slow'?label:'UI quality '+label,protocol:'http',host:'127.0.0.1',port,status:label==='Mixed'?'inactive':'active'
    }))
    files.push(...Array.from({length:201},(_,i)=>({name:'Across pages '+i,protocol:'http',host:'invalid/path',port:i+1})))
    assert.equal((await origin.call('admin/proxies/data','POST',{data:{proxies:files,accounts:[]}})).proxy_created,205)
    let before
    for (let i=0;i<300;i++) {
      before=await list(origin.base,origin.auth.access_token)
      if (before.every(row=>row.latency_status==='failed')) break
      await delay(150)
    }
    assert.ok(before.length===205 && before.every(row=>row.latency_status==='failed'))
    const ids=Object.fromEntries(before.map(r=>[r.name,r.id]))
    docker('exec',origin.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',origin.id)
    const volume=['--volumes-from',origin.id]
    const hosts=['ip-api.com','api64.ipify.org',...targets].flatMap((h,i)=>['--add-host',h+':192.0.2.'+(i+1)])
    const next=start(containers,image,[...volume,...hosts,'-v',path.join(dir,'ca.pem')+':/run/test-ca.pem:ro','-e','SSL_CERT_FILE=/run/test-ca.pem'])
    let base=await address(next)
    const mock=docker('run','-d','--network','container:'+next,'--read-only','--cap-drop=ALL','-v',dir+':/fixtures:ro','node:22-bookworm-slim','node','-e','('+serve.toString()+')()')
    containers.push(mock)
    const token=origin.auth.access_token
    const ordinary=await request(base,'/api/v1/auth/login','POST',null,member)
    for (const width of [1280,390]) {
      const denied=await open(browser,base,ordinary,width)
      await denied.waitForURL(u=>!u.pathname.startsWith('/admin'))
      await denied.close()
      await request(base,quality(ids.Slow),'POST',ordinary.access_token,{},403)
      const page=await open(browser,base,origin.auth,width)
      await exercisePage(page,width,ids)
      await page.close()
    }
    const pathSlow=quality(ids.Slow)
    const single=name=>request(base,quality(ids[name]),'POST',token)
    const mixedId=ids['UI quality Mixed']
    const cached=()=>JSON.parse(docker('run','--rm','--network','none',...volume,'--read-only','--user','10001:10001','node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "const db=new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite',{readOnly:true});console.log(db.prepare('SELECT observation FROM proxy_latency WHERE proxy_id=?').get(process.argv[1]).observation)",mixedId))
    assert.equal(cached().quality_cf_ray,'case-81')
    await request(base,root+'/'+mixedId+'/test','POST',token)
    assert.equal(cached().quality_cf_ray,'case-81')
    control(mock,'boundary')
    const bounded=await single('UI quality Mixed')
    assert.deepEqual(bounded.items.map(i=>i.status),['pass','warn','pass','challenge'])
    assert.equal(bounded.score,60)
    assert.equal(bounded.grade,'C')
    assert.ok(!Object.hasOwn(bounded.items[3],'cf_ray'))
    control(mock,'warn')
    const warned=await single('UI quality Mixed')
    assert.equal(warned.score,90)
    assert.equal(warned.grade,'A')
    assert.equal(cached().quality_status,'warn')
    control(mock,'badcert')
    const deniedCert=await single('UI quality Mixed')
    assert.deepEqual(deniedCert.items.map(i=>i.status),['pass','pass','fail','pass'])
    assert.equal(deniedCert.items[2].http_status,undefined)
    const sql = statement=>docker('run','--rm','--network','none',...volume,'--read-only','--user','10001:10001',
      'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite').exec(process.argv[1])",statement)
    const prior=cached()
    control(mock,'clear')
    sql("CREATE TRIGGER refuse_quality BEFORE UPDATE ON proxy_latency BEGIN SELECT RAISE(ABORT,'synthetic'); END")
    try {
      assert.equal((await single('UI quality Mixed')).score,100)
      assert.deepEqual(cached(),prior)
    } finally { sql('DROP TRIGGER refuse_quality') }
    const slowRow=async()=>(await request(base,root+'?search=Slow','GET',token)).items[0]
    const busy=()=>single('Slow')
    for (const [mode,error] of [['hold','等待响应头超时'],['body','读取响应失败']]) {
      control(mock,mode)
      const result=await busy()
      assert.equal(result.failed_count,1)
      assert.ok(result.items[1].message.includes(error))
      assert.equal(result.items[1].http_status,mode==='body'?401:undefined)
      assert.equal(result.items[3].status,'pass')
      control(mock,'release')
    }
    control(mock,'hold')
    const changed=busy()
    await pending(mock,1)
    await request(base,root+'/'+ids.Slow,'PUT',token,{port:18305})
    control(mock,'release')
    assert.equal((await changed).score,100)
    assert.ok(!Object.hasOwn(await slowRow(),'quality_checked'))
    await request(base,root+'/'+ids.Slow,'PUT',token,{port:18304})
    const other=await request(base,'/api/v1/auth/login','POST',null,origin.admin)
    control(mock,'hold')
    const revoked=request(base,pathSlow,'POST',other.access_token,{},403)
    await pending(mock,1)
    await request(base,'/api/v1/auth/logout','POST',null,{refresh_token:other.refresh_token})
    control(mock,'release')
    await revoked
    assert.ok(!Object.hasOwn(await slowRow(),'quality_checked'))
    control(mock,'hold')
    const stop=new AbortController()
    const cancelled=fetch(base+pathSlow,{method:'POST',headers:{Authorization:'Bearer '+token},signal:stop.signal}).catch(e=>e.name)
    await pending(mock,1)
    stop.abort()
    assert.equal(await cancelled,'AbortError')
    await pending(mock,0)
    control(mock,'release')
    assert.ok(!Object.hasOwn(await slowRow(),'quality_checked'))
    control(mock,'clear')
    assert.equal((await single('UI quality Mixed')).score,100)
    assert.ok(!Object.hasOwn(cached(),'quality_cf_ray'))
    const saved=await list(base,token)
    assert.ok(saved.every(r=>!Object.hasOwn(r,'quality_cf_ray')))
    docker('stop',mock)
    docker('kill','--signal=KILL',next)
    docker('start',next)
    base=await address(next)
    assert.deepEqual(await list(base,token),saved)
    docker('exec',next,'easyapi','backup','/data/after.sqlite')
    docker('stop',next)
    for (const [snapshot,tag,expected,dest] of [['before',previous,before,'old'],['after',image,saved,'new'],['after',previous,saved,'rollback']]) {
      const key='EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
      docker('run','--rm','--network','none',...volume,'-e',key,tag,'restore','/data/'+snapshot+'.sqlite','/data/'+dest)
      const id=start(containers,tag,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+dest])
      const url=await address(id)
      const auth=await request(url,'/api/v1/auth/login','POST',null,origin.admin)
      assert.deepEqual(await list(url,auth.access_token),expected)
      docker('stop',id)
    }
    console.log('PASS original desktop/mobile quality reports, selected/filtered/empty and 201-row batches, HTTPS target statuses, roles, header/body timeout, in-flight edit/revoke/cancel, restart and three restores')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    fs.rmSync(dir,{recursive:true,force:true})
  }
}
main().catch(err=>{console.error(err);process.exitCode=1})
