// Supply the image built from this tree, and optionally the stage 0073 (schema 0064) image.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { isDeepStrictEqual } = require('node:util')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open, importedProxies } = require('./local-proxy-site.cjs')

const collection = '/api/v1/admin/proxies'
const stats = active => ({
  total_accounts: active,
  active_accounts: active,
  total_requests: null,
  success_rate: null,
  average_latency: null
})

async function edit(page, width, id, backupId, replacement) {
  const name = width === 1280 ? 'Primary' : 'Desktop edit'
  const row = page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card').filter({ hasText: name })
  const form = page.locator('#edit-proxy-form')
  const field = label => form.locator('label').filter({ hasText: label }).locator('..')
  const choose = async (label, text) => {
    await field(label).locator('.select-trigger').click()
    await page.locator('.select-dropdown-portal:visible').getByText(text, { exact: true }).click()
  }
  await row.locator('.views-admin-proxies-view__action-7').click()
  const nameInput = field(/^Name$/).locator('input')
  const password = form.locator('input[type=password]')
  if (width === 1280) {
    // Leaving the editor cancels the unsaved draft.
    await nameInput.fill('Discard draft')
    await page.getByRole('dialog').getByRole('button', { name: 'Cancel', exact: true }).click()
    await row.locator('.views-admin-proxies-view__action-7').click()
    assert.equal(await nameInput.inputValue(), 'Primary')
    await nameInput.fill('Desktop edit')
    await choose(/^Expiry fallback$/, 'Backup proxy')
    await choose(/^Backup proxy$/, 'Reserve (backup.invalid:80)')
    await form.locator('.date-time-picker').getByRole('button', { name: 'Clear', exact: true }).click()
  } else {
    assert.ok((await password.inputValue()).length > 0)
    assert.ok((await field(/^Backup proxy$/).innerText()).includes('Reserve'))
    await nameInput.fill('Mobile edit')
    await field(/^Host$/).locator('input').fill('rotated.invalid')
    await password.fill(replacement)
    await choose(/^Expiry fallback$/, 'No fallback')
  }
  const [result] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === collection + '/' + id && r.request().method() === 'PUT'),
    page.locator('button[form=edit-proxy-form]').click()
  ])
  assert.equal(result.status(), 200)
  const sent = result.request().postDataJSON()
  assert.equal(sent.expires_at, null)
  assert.equal(sent.backup_proxy_id, width === 1280 ? backupId : null)
  if (width === 1280) assert.ok(!Object.hasOwn(sent, 'password'))
  else assert.ok(sent.password === replacement)
  await form.waitFor({state:'hidden'})
  await page.getByText(width === 1280 ? 'Desktop edit' : 'Mobile edit', { exact: true }).first().waitFor()
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image, 'Pass a local EasyApi image')
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const origin = await site(containers, previous || image)
    const old = randomUUID()
    const replacement = randomUUID()
    const alias = randomUUID()
    const fixture = {
      proxies: [
        { name: 'Primary', host: 'primary.invalid', protocol: 'http', port: 80, proxy_key: alias, password: old, expires_at: 1900000000 },
        { name: 'Reserve', host: 'backup.invalid', protocol: 'http', port: 80 }
      ],
      accounts: [{ name: 'Linked', platform: 'openai', type: 'apikey', credentials: { api_key: randomUUID() }, proxy_key: alias }]
    }
    const imported = await origin.call('admin/accounts/data', 'POST', { data: fixture })
    assert.ok(imported.proxy_created === 2 && imported.account_created === 1)
    const member = {email:'user@example.test',password:randomUUID()}
    await origin.call('admin/users','POST',member)
    const original = await importedProxies(origin, 2)
    const id = original.find(p => p.name === 'Primary').id
    const backupId = original.find(p => p.name === 'Reserve').id
    docker('exec',origin.id,'easyapi','backup','/data/before.sqlite')
    docker('stop', origin.id)
    const shared = ['--volumes-from',origin.id]
    const server = start(containers, image, shared)
    let base = await address(server)
    const get = path => request(base,path,'GET',origin.auth.access_token)
    assert.ok(isDeepStrictEqual((await get(collection)).items, original))
    const detail = collection + '/' + id
    const linked = await get(detail + '/accounts')
    assert.equal(linked.length, 1)
    const ordinary = await request(base,'/api/v1/auth/login','POST',null,member)
    await request(base, detail + '/stats', 'GET', ordinary.access_token, undefined, 403)
    assert.deepEqual(await get(detail + '/stats'), stats(1))
    for (const width of [1280,390]) {
      const denied = await open(browser,base,ordinary,width)
      await denied.waitForURL(u => !u.pathname.startsWith('/admin'))
      await denied.close()
      const page = await open(browser,base,origin.auth,width)
      let writes = 0
      page.on('request',r => {if(r.method()==='PUT' && new URL(r.url()).pathname===detail) writes++})
      await edit(page,width,id,backupId,replacement)
      assert.equal(writes,1)
      const saved = await get(detail)
      assert.ok(saved.password === (width === 1280 ? old : replacement))
      assert.equal(saved.backup_proxy_id,width === 1280 ? backupId : null)
      await page.close()
    }
    await request(base,detail,'PUT',ordinary.access_token,{name:'unauthorized'},403)
    const expected = await get(detail)
    assert.equal(expected.name,'Mobile edit')
    assert.equal(expected.host,'rotated.invalid')
    // A second UUID may be edited to exactly the same network identity. The
    // legacy wire key then has two owners, while Primary's opaque alias has one.
    await request(base, collection + '/' + backupId, 'PUT', origin.auth.access_token,
      { host: expected.host, password: replacement })
    const account = (name, key) => ({
      name, proxy_key: key, platform: 'openai', type: 'apikey', credentials: { api_key: randomUUID() }
    })
    const importedAgain = await request(base, '/api/v1/admin/accounts/data', 'POST', origin.auth.access_token,
      { data: { proxies: [], accounts: [
        account('Ambiguous', ['http',expected.host,'80','',replacement].join('|')),
        account('Unique alias', alias)
      ] } })
    assert.equal(importedAgain.account_failed, 1)
    assert.equal(importedAgain.account_created, 1)
    const afterLinked = await get(detail + '/accounts')
    assert.deepEqual(afterLinked.map(a => a.name).sort(), ['Linked','Unique alias'])
    assert.deepEqual(await get(collection + '/' + backupId + '/accounts'), [])
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    assert.ok(isDeepStrictEqual(await get(detail),expected))
    assert.ok(isDeepStrictEqual(await get(detail+'/accounts'),afterLinked))
    assert.deepEqual(await get(detail + '/stats'), stats(2))
    assert.deepEqual(await get(collection + '/' + backupId + '/stats'), stats(0))
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    for (const [backup,tag] of [['after',image],['before',previous || image]]) {
      // Restore with the binary matching the snapshot's recorded migration checksums.
      docker('run','--rm','--network','none','--read-only','--cap-drop=ALL','--security-opt=no-new-privileges',
        ...shared,'-e',key,tag,'restore','/data/'+backup+'.sqlite','/data/'+backup)
      const recovered = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+backup])
      const restored = await address(recovered)
      const auth = await request(restored,'/api/v1/auth/login','POST',null,origin.admin)
      const rows = (await request(restored,collection,'GET',auth.access_token)).items
      const match = rows.find(p => p.id === id)
      assert.ok(match && match.password === (backup === 'after' ? replacement : old))
      assert.equal(match.name,backup === 'after' ? 'Mobile edit' : 'Primary')
      const reserve = rows.find(p => p.id === backupId)
      assert.ok(reserve && reserve.account_count === 0)
      if (backup === 'after') {
        assert.ok(reserve.host === match.host && reserve.password === match.password)
        assert.deepEqual(await request(restored, detail + '/stats','GET',auth.access_token), stats(2))
      } else {
        assert.equal(reserve.host, 'backup.invalid')
      }
      assert.equal(match.account_count, backup === 'after' ? 2 : 1)
      assert.ok(isDeepStrictEqual(await request(restored,detail+'/accounts','GET',auth.access_token),
        backup === 'after' ? afterLinked : linked))
      docker('stop',recovered)
    }
    console.log('PASS desktop/mobile proxy edit, distinct UUIDs, unique/ambiguous references, direct account statistics and null request metrics, restart, post-edit restore and pre-edit rollback')
  } finally {
    try {await browser.close()} finally { for (const id of containers.reverse()) docker('rm','-f','-v',id) }
  }
}

main().catch(e => { console.error('FAIL proxy edit', e.name, e.stack?.match(/check-proxy-edit.cjs:(\d+)/)?.[1], Number.isInteger(e.actual) ? e.actual : '');process.exitCode=1 })
