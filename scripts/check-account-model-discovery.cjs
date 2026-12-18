const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site } = require('./local-proxy-site.cjs')

async function run() {
  const containers = []
  const network = 'catalog-' + randomUUID()
  const secret = randomUUID()
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  docker('network', 'create', '--internal', network)
  try {
    const provider = docker('run', '-d', '--network', network, '--network-alias', 'provider',
      '-e', 'TEST_KEY=' + secret, 'node:22-bookworm-slim', 'node', '-e', `
        const hits = {}
        require('node:http').createServer((req, res) => {
          if (req.url === '/counts') return res.end(JSON.stringify(hits))
          hits[req.url] = (hits[req.url] || 0) + 1
          if (req.url === '/relay/antigravity/v1/models') {
            if (req.headers['x-api-key'] !== process.env.TEST_KEY || req.headers.authorization || req.headers['x-catalog-fixture']) {
              res.writeHead(401); return res.end()
            }
            return res.end(JSON.stringify({data:[{id:'relay-fixture'}]}))
          }
          if (req.url === '/compatible/v4/models') {
            if (req.headers.authorization !== 'Bearer '+process.env.TEST_KEY || req.headers['x-catalog-fixture']) {
              res.writeHead(401); return res.end()
            }
            return res.end(JSON.stringify({data:[{id:'compatible-fixture'}]}))
          }
          if (req.url === '/studio/v1beta/models') {
            if (req.headers.authorization !== 'Bearer '+process.env.TEST_KEY || req.headers['x-goog-api-key']) {
              res.writeHead(401); return res.end()
            }
            return res.end(JSON.stringify({models:[{name:'models/studio-oauth'}]}))
          }
          if (req.url.startsWith('/google/')) {
            if (req.url !== '/google/v1beta/models' || req.headers['x-goog-api-key'] !== process.env.TEST_KEY ||
                req.headers.authorization || req.headers['x-catalog-fixture']) {
              res.writeHead(401);return res.end()
            }
            return res.end(JSON.stringify({models:[{name:'models/gemini-fixture'}]}))
          }
          if (req.url === '/draft/v1/models' && req.headers.authorization === 'Bearer '+process.env.TEST_KEY) {
            return res.end(JSON.stringify({data:[{id:'draft-model',display_name:'Draft',reasoning:false,
              limit:{context:32000,output:2048},input_modalities:['text','image']}]}))
          }
          if (req.url.startsWith('/draft-error/') && req.headers.authorization === 'Bearer '+process.env.TEST_KEY) {
            res.writeHead(req.url.includes('/missing/') ? 404 : 503)
            return res.end('supplier detail must stay private')
          }
          const upstreamAccount = req.url.includes('/unsupported/')
          if (req.headers.authorization !== 'Bearer ' + process.env.TEST_KEY ||
              req.headers['x-catalog-fixture'] !== (upstreamAccount ? undefined : 'fixture-catalog-override')) {
            res.writeHead(401); return res.end()
          }
          if (upstreamAccount) res.writeHead(405)
          if (req.url.includes('/manual/')) {
            const count=hits[req.url]
            if(count===3){res.writeHead(503);return res.end('private detail')}
            if(count===4){res.writeHead(404);return res.end()}
            const model={id:'manual-text',reasoning:false,input_modalities:['text']}
            if(count===1) model.context_window=12345
            const data=count===1?[model]:[model,{id:'manual-new'}]
            return res.end(JSON.stringify({data}))
          }
          if (req.url.includes('/missing/')) res.writeHead(404)
          if (req.url.includes('/down/')) res.writeHead(503)
          setTimeout(() => res.end(JSON.stringify({data:[{slug:'models/live-a'},{id:'gpt-5.4'}],
            models:[{name:'live-a'}]})), /cancelled|archived/.test(req.url) ? 1500 : 250)
        }).listen(8000)
        require('node:http').createServer((req,res)=>{
          const expected = 'http://provider:8000/proxied/v2/models?variant=1'
          if(req.url !== expected || req.headers.authorization !== 'Bearer '+process.env.TEST_KEY) {
            res.writeHead(403); return res.end()
          }
          hits.proxy = (hits.proxy || 0)+1
          res.end(JSON.stringify([{id:'through-proxy'}]))
        }).listen(8001)
      `)
    containers.push(provider)
    const server = await site(containers, process.argv[2], ['--volume','/data',
      '-e','SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS=provider',
      '-e','SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP=true',
      '-e','SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS=true'])
    docker('network','connect',network,server.id)
    const preview = async (name) => {
      const res = await fetch(server.base+'/api/v1/admin/accounts/models/sync-upstream-preview',{
        method:'POST',headers:{Authorization:'Bearer '+server.auth.access_token,'Content-Type':'application/json'},
        body:JSON.stringify({platform:'openai',type:'apikey',api_key:secret,model_mapping:{alias:'private-target'},
          base_url:'http://provider:8000/draft-error/'+name})
      })
      return [res.status,await res.json()]
    }
    const [badStatus,badBody] = await preview('down')
    assert.equal(badStatus,502)
    assert.equal(badBody.message,'Upstream model list request failed with HTTP 503')
    const [missingStatus,missingBody] = await preview('missing')
    assert.equal(missingStatus,200)
    assert.deepEqual(missingBody.data.models,['private-target'])
    assert.equal(missingBody.data.warnings[0].code,'upstream_model_metadata_incomplete')
    const googlePreview = 'admin/accounts/models/sync-upstream-preview'
    const googleDraft = {platform:'gemini',type:'apikey',api_key:secret,
      base_url:'http://provider:8000/google/v1beta/models/'}
    const googleCatalog = await server.call(googlePreview,'POST',googleDraft)
    assert.deepEqual(googleCatalog.models,['gemini-fixture'])
    assert.equal(googleCatalog.warnings[0].code,'upstream_model_metadata_incomplete')
    const invalid = await fetch(server.base+'/api/v1/'+googlePreview,{
      method:'POST',headers:{Authorization:'Bearer '+server.auth.access_token,'Content-Type':'application/json'},
      body:JSON.stringify({...googleDraft,base_url:'ftp://provider'})
    })
    assert.equal(invalid.status,400)
    assert.equal((await invalid.json()).message,'Invalid Gemini base URL')
    for (const platform of ['kimi','zhipu','deepseek','minimax','opencode_go']) {
      const catalog = await server.call(googlePreview,'POST',{
        platform,type:'apikey',api_key:secret,base_url:'http://provider:8000/compatible/v4'
      })
      assert.deepEqual(catalog.models,['compatible-fixture'])
    }
    const createManagementKey = async policy => (await server.call('admin/settings/admin-api-keys','POST',{
      name:randomUUID(),enabled:true,confirm_full_access:policy.full_access === true,policy
    })).key
    const fullKey = await createManagementKey({full_access:true})
    const restrictedKey = await createManagementKey({global_permissions:['models.defaults.read']})
    const keyedPost = (route,key,body) => fetch(server.base+'/api/v1/'+route,{
      method:'POST',headers:{'x-api-key':key,'Content-Type':'application/json'},
      body:JSON.stringify(body)
    })
    for (const [platform,kind,status,message] of [
      ['openai','oauth',502,'Failed to request OpenAI Codex model list'],
      ['anthropic','bedrock',400,'Unsupported Anthropic account type for upstream model sync: bedrock'],
      ['other','apikey',400,'Unsupported platform for upstream model sync: other']
    ]) {
      const res = await keyedPost(googlePreview,fullKey,{platform,type:kind,api_key:secret})
      assert.equal(res.status,status)
      assert.equal((await res.json()).message,message)
    }
    const relayDraft = {platform:'antigravity',type:'apikey',api_key:secret,base_url:'http://provider:8000/relay/'}
    assert.equal((await keyedPost(googlePreview,restrictedKey,relayDraft)).status,403)
    const relayPreview = await keyedPost(googlePreview,fullKey,relayDraft)
    assert.equal(relayPreview.status,200)
    assert.deepEqual((await relayPreview.json()).data.models,['relay-fixture'])
    for (const base_url of ['', 'https://daily-cloudcode-pa.sandbox.googleapis.com/']) {
      const response = await fetch(server.base+'/api/v1/'+googlePreview,{
        method:'POST',headers:{Authorization:'Bearer '+server.auth.access_token,'Content-Type':'application/json'},
        body:JSON.stringify({...relayDraft,base_url})
      })
      assert.equal(response.status,400)
      assert.match((await response.json()).message,/compatible gateway base URL/)
    }
    const names = ['available','missing','down','proxied','unsupported','cancelled','archived','manual','google']
    const rows = names.map(name => ({name,platform:'openai',type:name==='unsupported'?'upstream':'apikey',credentials:{
      api_key:secret,base_url:'http://provider:8000/'+name+'/v2?variant=1',
      model_mapping:{alias:'target'},header_override_enabled:true,header_overrides:{'X-Catalog-Fixture':'fixture-catalog-override'}
    }}))
    const alias = randomUUID()
    const google=rows.find(row=>row.name==='google')
    google.platform='gemini'
    google.credentials.base_url='http://provider:8000/google/v1beta/'
    delete google.credentials.model_mapping
    rows.find(row=>row.name==='manual').credentials.model_mapping={'manual-text':'manual-text'}
    rows.find(row=>row.name==='proxied').proxy_key = alias
    const proxies = [{name:'catalog HTTP proxy',protocol:'http',host:'provider',port:8001,proxy_key:alias}]
    rows.push({
      name:'compatible-relay',platform:'antigravity',type:'apikey',credentials:{
        api_key:secret,base_url:'http://provider:8000/relay/antigravity/',
        header_override_enabled:true,header_overrides:{'X-Catalog-Fixture':'fixture-catalog-override'}
      }
    })
    for (const [name, mode] of [['studio','ai_studio'],['project','']]) {
      rows.push({name,platform:'gemini',type:'oauth',credentials:{
        oauth_type:mode,project_id:mode?'':'fixture-project',access_token:secret,expires_at:4102444800,
        base_url:'http://provider:8000/studio'
      }})
    }
    const imported = await server.call('admin/accounts/data','POST',{data:{accounts:rows,proxies}})
    assert.equal(imported.account_created,12)
    const {items} = await server.call('admin/accounts?page_size=100','GET')
    const route = name => 'admin/accounts/'+items.find(row=>row.name===name).id+'/models'
    const relaySync = route('compatible-relay')+'/sync-upstream'
    assert.equal((await keyedPost(relaySync,restrictedKey)).status,403)
    const relay = await keyedPost(relaySync,fullKey)
    assert.equal(relay.status,200)
    assert.deepEqual((await relay.json()).data.models,['relay-fixture'])
    assert.deepEqual((await server.call(route('studio')+'/sync-upstream','POST')).models,['studio-oauth'])
    const project = await fetch(server.base+'/api/v1/'+route('project')+'/sync-upstream',{
      method:'POST',headers:{Authorization:'Bearer '+server.auth.access_token}
    })
    assert.equal(project.status,400)
    assert.match((await project.json()).message,/Code Assist/)
    const gemini=await server.call(route('google')+'/sync-upstream','POST')
    assert.deepEqual(gemini.models,['gemini-fixture'])
    const member={email:'catalog-member@example.test',password:randomUUID()}
    await server.call('admin/users','POST',member)
    const memberAuth=await request(server.base,'/api/v1/auth/login','POST',null,member)
    await request(server.base,'/api/v1/'+route('manual')+'/sync-upstream','POST',memberAuth.access_token,undefined,403)
    const ids = async name => (await server.call(route(name),'GET')).map(m=>m.id)
    for (const result of await Promise.all(Array.from({length:4},()=>ids('available')))) {
      assert.deepEqual(result,['live-a'])
    }
    for (let i=0;i<2;i++) {
      assert.deepEqual(await ids('proxied'),['through-proxy'])
      assert.deepEqual(await ids('missing'),['target'])
      assert.deepEqual(await ids('unsupported'),['target'])
    }
    const counts = () => JSON.parse(docker('exec',provider,'node','-e',
      "fetch('http://localhost:8000/counts').then(r=>r.text()).then(console.log)"))
    const [failed,direct] = await Promise.all([
      Promise.all(Array.from({length:3},()=>ids('down'))),
      server.call(route('down')+'?direct=true','GET'),
    ])
    for (const result of failed) assert.deepEqual(result,['alias'])
    assert.ok(direct.some(model=>model.id==='gpt-5.3-codex-spark'))
    assert.ok(direct.every(model=>model.id!=='alias'))
    assert.equal(counts()['/down/v2/models?variant=1'],1,'one shared supplier failure')
    assert.deepEqual(await ids('down'),['alias'])
    const controller = new AbortController()
    const pending = fetch(server.base+'/api/v1/'+route('cancelled'),{
      headers:{Authorization:'Bearer '+server.auth.access_token},signal:controller.signal,
    })
    for (let attempt=0;attempt<10 && !counts()['/cancelled/v2/models?variant=1'];attempt++) {
      await new Promise(resolve=>setTimeout(resolve,50))
    }
    assert.equal(counts()['/cancelled/v2/models?variant=1'],1)
    controller.abort()
    await assert.rejects(pending,{name:'AbortError'})
    assert.deepEqual(await ids('cancelled'),['live-a'])
    const archived = fetch(server.base+'/api/v1/'+route('archived'),{
      headers:{Authorization:'Bearer '+server.auth.access_token},
    })
    for (let attempt=0;attempt<10 && !counts()['/archived/v2/models?variant=1'];attempt++) {
      await new Promise(resolve=>setTimeout(resolve,50))
    }
    assert.equal(counts()['/archived/v2/models?variant=1'],1)
    const archivedId = items.find(row=>row.name==='archived').id
    await server.call('admin/accounts/'+archivedId,'DELETE')
    assert.equal((await archived).status,404)
    const active = await server.call('admin/accounts','GET')
    assert.ok(active.items.every(row=>row.id!==archivedId))
    docker('restart',server.id)
    const restartedBase = await address(server.id)
    for (const width of [1280,390]) {
      const mobile = width === 390
      const page = await open(browser,restartedBase,server.auth,width,mobile)
      try {
        await page.goto(restartedBase+'/admin/accounts')
        const row = page.locator(mobile?'.data-table__mobile-card':'tbody tr').filter({
          has:page.getByText('available',{exact:true})
        })
        const more = row.locator('.views-admin-accounts-view__action-9')
        await more.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}))
        await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
        const activate = control => mobile ? control.tap() : control.click()
        await activate(more)
        await activate(page.locator('.action-menu-content').getByRole('button',{name:'Test Connection',exact:true}))
        await page.getByRole('dialog').getByText('live-a',{exact:true}).waitFor()
        await page.reload()
        await activate(page.getByRole('button',{name:'Create Account',exact:true}))
        const dialog=page.getByRole('dialog')
        await activate(dialog.getByRole('button',{name:'OpenAI',exact:true}))
        await activate(dialog.getByRole('button',{name:/^API Key/}))
        const fields=dialog.locator('.components-account-create-account-modal__panel-23')
        await fields.locator('input[type=text]').first().fill('http://provider:8000/draft')
        await fields.locator('input[type=password]').first().fill(secret)
        const [response]=await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname.endsWith('/models/sync-upstream-preview')),
          activate(dialog.getByRole('button',{name:'Sync upstream supported models'}))
        ])
        assert.equal(response.status(),200)
        const catalog=(await response.json()).data
        assert.deepEqual(catalog.models,['draft-model'])
        assert.deepEqual(catalog.metadata['draft-model'],{id:'draft-model',display_name:'Draft',
          reasoning:false,context_window:32000,max_output_tokens:2048,input_modalities:['text','image']})
        await dialog.getByText('draft-model',{exact:true}).first().waitFor()
        await page.reload()
        const manualRow=page.locator(mobile?'.data-table__mobile-card':'tbody tr').filter({
          has:page.getByText('manual',{exact:true})
        })
        await activate(manualRow.locator('.views-admin-accounts-view__action-7'))
        const [synced]=await Promise.all([
          page.waitForResponse(r=>new URL(r.url()).pathname.endsWith('/models/sync-upstream')),
          activate(dialog.getByRole('button',{name:'Sync upstream supported models'}))
        ])
        assert.equal(synced.status(),200)
        const data=(await synced.json()).data
        assert.equal(data.metadata['manual-text'].context_window,12345)
        if(mobile) assert.equal(data.warnings[0].code,'upstream_model_metadata_partial')
        await dialog.getByText(mobile?'manual-new':'manual-text',{exact:true}).first().waitFor()
        await page.reload()
        await activate(page.getByRole('button',{name:'Create Account',exact:true}))
        await activate(dialog.getByRole('button',{name:'Gemini',exact:true}))
        await activate(dialog.getByRole('button',{name:/^API Key/}))
        await fields.locator('input[type=text]').first().fill('http://provider:8000/google')
        await fields.locator('input[type=password]').first().fill(secret)
        await activate(dialog.getByRole('button',{name:'Sync upstream supported models'}))
        await dialog.getByText('gemini-fixture',{exact:true}).first().waitFor()
        await page.reload()
        const geminiRow=page.locator(mobile?'.data-table__mobile-card':'tbody tr').filter({has:page.getByText('google',{exact:true})})
        await activate(geminiRow.locator('.views-admin-accounts-view__action-7'))
        await activate(dialog.getByRole('button',{name:'Sync upstream supported models'}))
        await dialog.getByText('gemini-fixture',{exact:true}).first().waitFor()
      } finally { await page.close() }
    }
    const manualURL=restartedBase+'/api/v1/'+route('manual')
    const headers={Authorization:'Bearer '+server.auth.access_token}
    assert.equal((await fetch(manualURL+'/sync-upstream',{method:'POST',headers})).status,502)
    const cached=await fetch(manualURL,{headers})
    assert.deepEqual((await cached.json()).data.map(m=>m.id),['manual-new','manual-text'])
    const fallback=await fetch(manualURL+'/sync-upstream',{method:'POST',headers})
    assert.equal(fallback.status,200)
    assert.deepEqual((await fallback.json()).data.models,['manual-text'])
    const restored=await fetch(manualURL+'/sync-upstream',{method:'POST',headers})
    assert.equal(restored.status,200)
    assert.equal((await restored.json()).data.metadata['manual-text'].context_window,12345)
    const hits = counts()
    assert.deepEqual(hits,{'/available/v2/models?variant=1':1,'/missing/v2/models?variant=1':1,
      '/down/v2/models?variant=1':2,'/unsupported/v2/models?variant=1':1,
      '/cancelled/v2/models?variant=1':1,'/archived/v2/models?variant=1':1,'/draft/v1/models':2,
      '/draft-error/down/v1/models':1,'/draft-error/missing/v1/models':1,'/manual/v2/models?variant=1':5,
      '/google/v1beta/models':6,'/compatible/v4/models':5,'/relay/antigravity/v1/models':2,'/studio/v1beta/models':1,proxy:1})
    const activeAfter = await fetch(restartedBase+'/api/v1/admin/accounts',{headers:{Authorization:'Bearer '+server.auth.access_token}})
    assert.equal((await activeAfter.json()).data.total,active.total)
    console.log('Verified concurrent discovery, HTTP proxy, restart, desktop/mobile picker, 404/405 fallback and 503 retry')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-f','-v',id)
    docker('network','rm',network)
  }
}
run().catch(error=>{console.error(error.message);process.exitCode=1})
