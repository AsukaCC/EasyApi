// Exercise the original desktop selection and mobile filtered editor against two Docker versions.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

const accounts = '/api/v1/admin/accounts'
const bulk = accounts + '/bulk-update'
const prefix = 'Bulk scalar fixture'
const names = [prefix + ' A', prefix + ' B']
const outside = 'Outside scalar selection'

async function edit(browser, base, auth, width, ids, values) {
  const page = await open(browser, base, auth, width)
  try {
    await page.goto(base + '/admin/accounts')
    await page.getByPlaceholder('Search accounts...').fill(prefix)
    await page.getByRole('button', {name:'Select all results (2)',exact:true}).waitFor()
    const selected = width === 1280
    if (selected) {
      for (const name of names) {
        const row = page.locator('tbody tr').filter({has:page.getByText(name,{exact:true})})
        await row.getByRole('checkbox').check()
      }
    }
    const show = page.getByRole('button', {name:selected ? 'Bulk Edit' : 'Update Accounts',exact:true})
    const dialog = page.getByRole('dialog')
    let writes = 0
    page.on('request', r => {if (new URL(r.url()).pathname === bulk && r.method() === 'POST') writes++})
    await show.click()
    await dialog.locator('#bulk-edit-priority-enabled').check()
    await dialog.locator('#bulk-edit-priority').fill('99')
    await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
    await dialog.waitFor({state:'hidden'})
    assert.equal(writes,0)
    await show.click()
    for (const field of ['concurrency','priority','load_factor']) {
      const id = '#bulk-edit-' + field.replace('_','-')
      await dialog.locator(id + '-enabled').check()
      await dialog.locator(id).fill(values[field] ? String(values[field]) : '')
    }
    await dialog.locator('#bulk-edit-status-enabled').check()
    await dialog.locator('#bulk-edit-status [aria-expanded]').click()
    await page.getByRole('option',{name:selected ? 'Inactive' : 'Active',exact:true}).click()
    const [response] = await Promise.all([
      page.waitForResponse(r => new URL(r.url()).pathname === bulk && r.request().method() === 'POST'),
      dialog.getByRole('button',{name:'Update Accounts',exact:true}).click()
    ])
    assert.equal(response.status(),200)
    const body = response.request().postDataJSON()
    const {account_ids,filters,...sent} = body
    assert.deepEqual(sent,values)
    if (selected) assert.deepEqual(account_ids.toSorted(),ids.toSorted())
    else assert.equal(filters.search,prefix)
    const result = (await response.json()).data
    assert.deepEqual(result.success_ids.toSorted(),ids.toSorted())
    assert.deepEqual(result.failed_ids,[])
    await dialog.waitFor({state:'hidden'})
    assert.equal(writes,1)
    console.log('PASS ' + width + 'px original account bulk editor, cancel, submit, refresh')
  } finally {await page.close()}
}

const read = (url, id, token) => request(url, accounts+'/'+id, 'GET', token)
const project = a => [a.id,a.name,a.concurrency,a.priority,a.load_factor ?? null,a.status,a.schedulable]
async function run() {
  const [image,previous] = process.argv.slice(2)
  assert.ok(image && previous, 'Pass the new and preceding Docker images')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers,previous)
    const original = [...names,outside].map(name => ({
      name,platform:'openai',type:'apikey',concurrency:2,priority:3,credentials:{api_key:randomUUID()}
    }))
    const imported = await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts:original}})
    assert.equal(imported.account_created,3)
    const list = (await old.call('admin/accounts','GET')).items
    const ids = names.map(name => list.find(a => a.name === name).id)
    const other = list.find(a => a.name === outside)
    const member = {email:'member@example.test',password:randomUUID()}
    await old.call('admin/users','POST',member)
    const user = await request(old.base,'/api/v1/auth/login','POST',null,member)
    const volume = ['--volumes-from',old.id]
    docker('exec',old.id,'easyapi','backup','/data/prior.sqlite')
    docker('stop',old.id)
    const server = start(containers,image,volume)
    let url = await address(server)
    const token = old.auth.access_token
    const check = async (base, jwt, expected) => {
      for (const [i,id] of ids.entries()) {
        assert.deepEqual(project(await read(base,id,jwt)),[id,names[i],...expected,true])
      }
      assert.deepEqual(project(await read(base,other.id,jwt)),project(other))
    }
    const before = [2,3,null,'active']
    const desktop = {concurrency:7,priority:11,load_factor:18,status:'inactive'}
    const mobile = {concurrency:3,priority:5,load_factor:0,status:'active'}
    const saved = [7,11,18,'inactive']
    await check(url,token,before)
    await request(url,bulk,'POST',user.access_token,{account_ids:ids,...desktop},403)
    for (const width of [1280,390]) {
      const memberPage = await open(browser,url,user,width)
      try {
        await memberPage.goto(url + '/admin/accounts')
        await memberPage.waitForURL(u => !u.pathname.startsWith('/admin/'))
      } finally {await memberPage.close()}
    }
    await edit(browser,url,old.auth,1280,ids,desktop)
    await check(url,token,saved)
    docker('exec',server,'easyapi','backup','/data/fields.sqlite')
    await edit(browser,url,old.auth,390,ids,mobile)
    const newer = [3,5,18,'active']
    await check(url,token,newer)
    docker('kill','--signal=KILL',server)
    docker('start',server)
    url = await address(server)
    await check(url,token,newer)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [version,file,expected] of [[image,'fields',saved],[previous,'prior',before]]) {
      const directory = '/data/restored-'+file
      docker('run','--rm','--network','none',...volume,'-e',key,version,'restore','/data/'+file+'.sqlite',directory)
      const restored = start(containers,version,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR='+directory])
      const base = await address(restored)
      const admin = await request(base,'/api/v1/auth/login','POST',null,old.admin)
      await check(base,admin.access_token,expected)
      docker('stop',restored)
    }
    console.log('PASS prior data, scope, ordinary-user denial, SIGKILL, current snapshot and previous image rollback')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
run().catch(err => {console.error(err);process.exitCode=1})
