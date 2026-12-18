// Verify the original selected and filtered group editor on a disposable Docker volume.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/accounts'
const bulk = root + '/bulk-update'
const prefix = 'Selected group fixture'
async function edit(browser, base, auth, width, names, ids, groupIds) {
  const page = await open(browser, base, auth, width)
  try {
    await page.goto(base+'/admin/accounts')
    await Promise.all([
      page.waitForResponse(res => {
        const u = new URL(res.url())
        return u.pathname === root && u.searchParams.get('search') === prefix && res.ok()
      }),
      page.getByPlaceholder('Search accounts...').fill(prefix)
    ])
    await page.getByRole('button',{name:'Select all results (2)',exact:true}).waitFor()
    if (width === 1280) {
      for (const name of names) {
        const row = page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})})
        await row.getByRole('checkbox').check()
      }
    }
    const openEditor = page.getByRole('button',{name:width === 1280 ? 'Bulk Edit' : 'Update Accounts',exact:true})
    const dialog = page.getByRole('dialog')
    let writes = 0
    page.on('request',req => { if (new URL(req.url()).pathname === bulk && req.method()==='POST') writes++ })
    await openEditor.click()
    await dialog.locator('#bulk-edit-groups-enabled').check()
    await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
    await dialog.waitFor({state:'hidden'})
    assert.equal(writes,0)
    await openEditor.click()
    await dialog.locator('#bulk-edit-groups-enabled').check()
    for (const id of groupIds) await dialog.locator('#bulk-edit-groups input[value="'+id+'"]').check()
    const [response] = await Promise.all([
      page.waitForResponse(r => new URL(r.url()).pathname === bulk && r.request().method()==='POST'),
      dialog.getByRole('button',{name:'Update Accounts',exact:true}).click()
    ])
    assert.equal(response.status(),200)
    const sent = response.request().postDataJSON()
    assert.deepEqual(sent.group_ids, groupIds)
    if (width === 390) {
      assert.equal(sent.filters.search,prefix)
      assert.ok(!('account_ids' in sent))
    } else assert.deepEqual(sent.account_ids.toSorted(),ids.toSorted())
    const result = (await response.json()).data
    assert.deepEqual(result.failed_ids,[])
    assert.deepEqual(result.success_ids.toSorted(),ids.toSorted())
    await dialog.waitFor({state:'hidden'})
    assert.equal(writes,1)
    console.log('PASS '+width+'px original bulk edit, cancelled draft, submitted '+groupIds.length+' group IDs and refreshed')
  } finally { await page.close() }
}

async function main() {
  const [image,previous] = process.argv.slice(2)
  assert.ok(image && previous,'Pass current and previous local images')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers,previous)
    const user = {email:'user@example.test',password:randomUUID()}
    await old.call('admin/users','POST',user)
    const groups = []
    for (const name of ['Bucket B','Bucket A']) groups.push((await old.call('admin/groups','POST',{name})).id)
    const names = [prefix+' A',prefix+' B']
    const input = [...names,'Outside selection'].map(name => ({name,platform:'openai',type:'apikey',credentials:{api_key:randomUUID()}}))
    const data = await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts:input},skip_default_group_bind:true})
    assert.equal(data.account_created,3)
    const all = (await old.call('admin/accounts','GET')).items
    const ids = names.map(name => all.find(a => a.name===name).id)
    const outside = all.find(a => a.name==='Outside selection').id
    const volume = ['--volumes-from',old.id]
    docker('exec',old.id,'easyapi','backup','/data/before-groups.sqlite')
    docker('stop',old.id)
    const server = start(containers,image,volume)
    let base = await address(server)
    const ordinary = await request(base,'/api/v1/auth/login','POST',null,user)
    await request(base,bulk,'POST',ordinary.access_token,{account_ids:ids,group_ids:groups},403)
    for (const width of [390,1280]) {
      const memberPage = await open(browser,base,ordinary,width)
      try {
        await memberPage.goto(base+'/admin/accounts')
        await memberPage.waitForURL(url => !url.pathname.startsWith('/admin/'))
      } finally { await memberPage.close() }
    }
    const check = async (url,token,expected) => {
      for (const id of ids) assert.deepEqual((await request(url,root+'/'+id,'GET',token)).group_ids,expected)
      assert.deepEqual((await request(url,root+'/'+outside,'GET',token)).group_ids,[])
    }
    await edit(browser,base,old.auth,1280,names,ids,groups)
    await check(base,old.auth.access_token,groups)
    docker('exec',server,'easyapi','backup','/data/groups.sqlite')
    await edit(browser,base,old.auth,390,names,ids,[])
    await check(base,old.auth.access_token,[])
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    await check(base,old.auth.access_token,[])
    const key='EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [version,file,expected] of [[image,'groups',groups],[previous,'before-groups',[]]]) {
      const directory='/data/restore-'+file
      docker('run','--rm','--network','none',...volume,'-e',key,version,'restore','/data/'+file+'.sqlite',directory)
      const restored=start(containers,version,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR='+directory])
      const restoredUrl=await address(restored)
      const admin=await request(restoredUrl,'/api/v1/auth/login','POST',null,old.admin)
      await check(restoredUrl,admin.access_token,expected)
      docker('stop',restored)
    }
    console.log('PASS selected membership order, clear filtered targets, original UUIDs, ordinary-user denial, restart and snapshot')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(err => {console.error(err);process.exitCode=1})
