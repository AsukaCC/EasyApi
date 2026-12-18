// Exercise the fixed Vue Quick Add form on an upgraded, disposable Docker volume.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open, importedProxies } = require('./local-proxy-site.cjs')
const path = '/api/v1/admin/proxies'

async function paste(page, width) {
  const create = page.getByRole('button', {name:'Create Proxy',exact:true}).first()
  const dialog = page.getByRole('dialog')
  const quick = dialog.getByRole('button',{name:'Quick Add'})
  const lines = dialog.locator('textarea')
  const openQuick = async () => {
    await create.click()
    await quick.click()
    assert.equal(await lines.inputValue(),'')
  }
  const requests = []
  page.on('request', r => {
    if (new URL(r.url()).pathname === path+'/batch' && r.method() === 'POST')
      requests.push(r.postDataJSON())
  })
  await openQuick()
  await lines.fill('invalid')
  assert.ok(await dialog.getByRole('button',{name:'Import 0 proxies'}).isDisabled())
  await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
  assert.equal(requests.length,0)
  const port = width === 1280 ? 18808 : 18809
  const text = ['https://127.0.0.1:1','http://127.0.0.1:'+port,'','socks5://127.0.0.1:'+port,'bad'].join('\n')
  for (const expected of [{created:1,skipped:1},{created:0,skipped:2}]) {
    await openQuick()
    await lines.fill(text)
    for (const label of ['2 valid','1 invalid','1 duplicate']) await dialog.getByText(label,{exact:true}).waitFor()
    const [r] = await Promise.all([
      page.waitForResponse(r => new URL(r.url()).pathname === path+'/batch' && r.request().method() === 'POST'),
      page.waitForResponse(r => new URL(r.url()).pathname === path && r.request().method() === 'GET'),
      dialog.getByRole('button',{name:'Import 2 proxies'}).click()
    ])
    assert.equal(r.status(),200)
    assert.deepEqual((await r.json()).data,expected)
    await dialog.waitFor({state:'hidden'})
    await page.getByText(expected.created ? 'Successfully imported 1 proxies, skipped 1 duplicates' : 'All 2 proxies already exist, skipped import',{exact:true}).first().waitFor()
  }
  assert.equal(requests.length,2)
  for (const body of requests) assert.deepEqual(body.proxies.map(r => [r.protocol,r.port]),[['https',1],['http',port]])
  return port
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous)
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers,previous)
    const member = {email:'member@example.test',password:randomUUID()}
    await old.call('admin/users','POST',member)
    await old.call('admin/proxies/data','POST',{data:{accounts:[],proxies:[{name:'Old',host:'127.0.0.1',port:1,protocol:'http',status:'inactive'}]}})
    const legacy = await importedProxies(old, 1)
    assert.equal(legacy.length,1)
    docker('exec',old.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',old.id)
    const volume = ['--volumes-from',old.id]
    const next = start(containers,image,[...volume,'--add-host','ip-api.com:192.0.2.1','--add-host','api64.ipify.org:192.0.2.2'])
    let base = await address(next)
    const mock = docker('run','-d','--network','container:'+next,'--read-only','--cap-drop=ALL','node:22-bookworm-slim','node','-e',`
      for (const port of [18808,18809]) require('node:http').createServer((req,res) => {
        if (req.url!=='http://ip-api.com/json/?lang=zh-CN') return res.writeHead(400).end()
        res.end(JSON.stringify({status:'success',query:'192.0.2.8'}))
      }).listen(port,'127.0.0.1')`)
    containers.push(mock)
    const denied = await request(base,'/api/v1/auth/login','POST',null,member)
    await request(base,path+'/batch','POST',denied.access_token,{},403)
    const token = old.auth.access_token
    const rows = async () => (await request(base,path,'GET',token)).items
    const ids = []
    for (const width of [1280,390]) {
      const ordinary = await open(browser,base,denied,width)
      await ordinary.waitForURL(u => !u.pathname.startsWith('/admin'))
      await ordinary.close()
      const page = await open(browser,base,old.auth,width)
      const port = await paste(page,width)
      let found
      for (let n=0;n<100;n++) {
        found = (await rows()).find(r => r.port===port)
        if (found?.latency_status==='success') break
        await new Promise(resolve => setTimeout(resolve,100))
      }
      assert.equal(found?.ip_address,'192.0.2.8')
      assert.equal(found.name,'default')
      ids.push(found.id)
      await page.close()
    }
    docker('stop',mock)
    docker('kill','--signal=KILL',next)
    docker('start',next)
    base = await address(next)
    assert.deepEqual(new Set((await rows()).map(r=>r.id)),new Set([legacy[0].id,...ids]))
    docker('exec',next,'easyapi','backup','/data/after.sqlite')
    docker('stop',next)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [name,tag] of [['before',previous],['after',image]]) {
      docker('run','--rm','--network','none',...volume,'-e',key,tag,'restore','/data/'+name+'.sqlite','/data/'+name)
      const restored = start(containers,tag,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+name])
      const url = await address(restored)
      const auth = await request(url,'/api/v1/auth/login','POST',null,old.admin)
      const saved = (await request(url,path,'GET',auth.access_token)).items
      if (name==='before') assert.deepEqual(saved,legacy)
      else {
        assert.deepEqual(new Set(saved.map(r=>r.id)),new Set([legacy[0].id,...ids]))
        const counts = await request(url,path+'/batch','POST',auth.access_token,{proxies:saved.map(r=>({...r,protocol:'https'}))})
        assert.deepEqual(counts,{created:0,skipped:3})
      }
      docker('stop',restored)
    }
    console.log('PASS Quick Add at 1280/390px, partial/all skips, role, probes, restart, old/new snapshot restore')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}

main().catch(e => {
  console.error('FAIL proxy batch', e.name, e.stack?.match(/check-proxy-batch.cjs:(\d+)/)?.[1])
  process.exitCode = 1
})
