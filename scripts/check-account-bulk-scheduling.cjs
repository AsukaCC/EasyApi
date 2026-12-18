// Exercise both original toolbar buttons against a disposable local Docker volume.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/accounts'
const bulk = root + '/bulk-update'
const search = 'Scheduling fixture'

async function toggle(browser, base, auth, width, names, ids, enabled) {
  const page = await open(browser, base, auth, width)
  try {
    await page.goto(base + '/admin/accounts')
    await Promise.all([
      page.waitForResponse(response => {
        const url = new URL(response.url())
        return url.pathname === root && url.searchParams.get('search') === search && response.ok()
      }),
      page.getByPlaceholder('Search accounts...').fill(search)
    ])
    await page.getByRole('button', {name:'Select all results (1001)',exact:true}).waitFor()
    const row = name => page.locator(width === 390 ? '.data-table__mobile-card' : 'tbody tr')
      .filter({has:page.getByText(name, {exact:true})})
    if (width === 390) {
      await page.getByRole('button', {name:'Select all results (' + ids.length + ')', exact:true}).click()
      await page.getByText('All ' + ids.length + ' account(s) selected', {exact:true}).waitFor()
    } else {
      for (const name of names) await row(name).getByRole('checkbox').check()
    }
    const action = page.getByRole('button', {name:enabled ? 'Enable Scheduling' : 'Disable Scheduling', exact:true})
    const [reply] = await Promise.all([
      page.waitForResponse(r => new URL(r.url()).pathname === bulk && r.request().method() === 'POST'),
      action.click()
    ])
    assert.equal(reply.status(), 200)
    const submitted = reply.request().postDataJSON()
    assert.equal(submitted.schedulable, enabled)
    assert.deepEqual(submitted.account_ids.toSorted(), ids.toSorted())
    const result = (await reply.json()).data
    assert.deepEqual(result.success_ids, submitted.account_ids)
    assert.equal(result.success, ids.length)
    assert.equal(result.failed, 0)
    await action.waitFor({state:'hidden'})
    await row(names[0]).getByRole('button', {name:enabled ? 'Scheduling enabled' : 'Scheduling disabled', exact:true}).waitFor()
    await page.reload()
    await page.getByPlaceholder('Search accounts...').fill(search)
    await row(names[0]).getByRole('button', {name:enabled ? 'Scheduling enabled' : 'Scheduling disabled', exact:true}).waitFor()
    console.log('PASS ' + width + 'px, ' + ids.length + ' accounts, original toolbar and persisted switch')
  } finally {
    await page.close()
  }
}

async function main() {
  const [image, previous] = process.argv.slice(2)
  assert.ok(image && previous, 'Pass current and previous local images')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const old = await site(containers, previous)
    const user = {email:'member@example.test', password:randomUUID()}
    await old.call('admin/users', 'POST', user)
    const accounts = Array.from({length:1001}, (_, i) => search + ' ' + String(i).padStart(4, '0'))
    const backup = {proxies:[], accounts:[...accounts,'Unselected'].map(name => ({
      name, platform:'openai', type:'apikey', credentials:{api_key:randomUUID()}
    }))}
    const receipt = await old.call('admin/accounts/data', 'POST', {data:backup})
    assert.equal(receipt.account_created, accounts.length + 1)
    const selected = []
    for (const page of [1,2]) {
      const result = await old.call('admin/accounts?lite=1&sort_by=name&page_size=1000&search=Scheduling&page=' + page, 'GET')
      selected.push(...result.items.map(a => a.id))
    }
    assert.equal(selected.length, accounts.length)
    const untouched = (await old.call('admin/accounts?search=Unselected', 'GET')).items[0].id
    const shared = ['--volumes-from',old.id]
    docker('exec', old.id, 'easyapi', 'backup', '/data/before-scheduling.sqlite')
    docker('stop', old.id)
    const server = start(containers, image, shared)
    let base = await address(server)
    const ordinary = await request(base, '/api/v1/auth/login', 'POST', null, user)
    await request(base, bulk, 'POST', ordinary.access_token, {account_ids:selected.slice(0,1),schedulable:false}, 403)
    for (const width of [1280,390]) {
      const memberPage = await open(browser, base, ordinary, width)
      try {
        await memberPage.goto(base + '/admin/accounts')
        await memberPage.waitForURL(url => !url.pathname.startsWith('/admin/'))
      } finally { await memberPage.close() }
    }
    await toggle(browser, base, old.auth, 1280, accounts.slice(0,2), selected.slice(0,2), false)
    await toggle(browser, base, old.auth, 390, accounts.slice(0,1), selected, false)
    await toggle(browser, base, old.auth, 1280, accounts.slice(0,2), selected.slice(0,2), true)
    const check = async (url, expectedDisabled, token = old.auth.access_token) => {
      const data = await request(url, root + '?search=Scheduling&status=unschedulable&page_size=1000', 'GET', token)
      assert.equal(data.total, expectedDisabled.length)
      assert.deepEqual(data.items.map(a => a.id).toSorted(), expectedDisabled.toSorted())
      const keep = await request(url, root + '/' + untouched, 'GET', token)
      assert.equal(keep.schedulable, true)
    }
    const disabled = selected.slice(2)
    await check(base, disabled)
    docker('exec', server, 'easyapi', 'backup', '/data/after-scheduling.sqlite')
    docker('kill', '--signal=KILL', server)
    docker('start', server)
    base = await address(server)
    await check(base, disabled)
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [tag, name, expected] of [[image, 'after', disabled], [previous, 'before', []]]) {
      const dir = '/data/' + name + '-restore'
      docker('run','--rm','--network','none',...shared,'-e',key,tag,'restore','/data/'+name+'-scheduling.sqlite',dir)
      const restored = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR='+dir])
      const url = await address(restored)
      const fresh = await request(url, '/api/v1/auth/login', 'POST', null, old.admin)
      await check(url, expected, fresh.access_token)
      docker('stop',restored)
    }
    console.log('PASS existing account data, admin and ordinary permissions, SIGKILL, restored snapshot and previous version rollback')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(err => {
  // Avoid dumping Playwright request details or assertion payloads on failure.
  const line = err.stack?.match(/check-account-bulk-scheduling\.cjs:(\d+)/)?.[1]
  console.error(`FAIL check-account-bulk-scheduling.cjs:${line || 0}`)
  process.exitCode = 1
})
