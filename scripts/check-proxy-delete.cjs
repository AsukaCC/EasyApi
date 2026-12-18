// Requires the current image and the preceding schema-0065 image.
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const { isDeepStrictEqual } = require('node:util')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open } = require('./local-proxy-site.cjs')
const route = '/api/v1/admin/proxies'

async function usePage(page, width, ids) {
  const row = name => page.locator(width === 1280 ? 'tbody tr' : '.data-table__mobile-card')
    .filter({ has: page.getByText(name, { exact: true }) })
  const bound = row('Bound')
  const single = row('Single ' + width)
  const batch = row('Batch ' + width)
  const remove = target => target.locator('.views-admin-proxies-view__action-8').click()
  const dialog = page.getByRole('dialog')
  const cancel = () => dialog.getByRole('button', {name: 'Cancel', exact: true}).click()
  const confirm = () => dialog.getByRole('button', {name: 'Delete', exact: true}).click()
  const toolbar = page.locator('button[title="Delete"].btn-danger')
  const writes = []
  page.on('request', r => {
    const path = new URL(r.url()).pathname
    if (r.method() === 'DELETE' || path === route + '/batch-delete' && r.method() === 'POST') writes.push(path)
  })
  await remove(bound)
  await page.getByText('This proxy is in use and cannot be deleted', {exact: true}).first().waitFor()
  assert.equal(await dialog.count(), 0)
  await remove(single)
  await cancel()
  assert.equal(writes.length, 0)
  await remove(single)
  const singlePath = route + '/' + ids['Single ' + width]
  const [deleted] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === singlePath && r.request().method() === 'DELETE'),
    confirm()
  ])
  assert.equal(deleted.status(), 200)
  await single.waitFor({state: 'detached'})

  await bound.getByRole('checkbox').check()
  await batch.getByRole('checkbox').check()
  await toolbar.click()
  await cancel()
  assert.deepEqual(writes, [singlePath])
  assert.ok(await bound.getByRole('checkbox').isChecked())
  await toolbar.click()
  const [mixed] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === route + '/batch-delete' && r.request().method() === 'POST'),
    confirm()
  ])
  assert.equal(mixed.status(), 200)
  const result = (await mixed.json()).data
  assert.deepEqual(result.deleted_ids, [ids['Batch ' + width]])
  assert.deepEqual(result.skipped.map(item => item.id), [ids.Bound])
  await batch.waitFor({state: 'detached'})
  await page.getByText('Deleted 1 proxies, skipped 1', {exact: true}).first().waitFor()
  assert.ok(!await bound.getByRole('checkbox').isChecked())
  assert.ok(await toolbar.isDisabled())
  assert.deepEqual(writes, [singlePath, route + '/batch-delete'])
}

async function interruptBatch(container, base, auth, admin) {
  const count = 2000
  const search = route + '?search=Crash%20probe&sort_by=name&sort_order=asc'
  const proxies = Array.from({length:count}, (_, i) => ({
    name:'Crash probe ' + i, host:'crash' + i + '.invalid', port:80, protocol:'http'
  }))
  const receipt = await request(base, route + '/data','POST',auth.access_token,{data:{proxies,accounts:[]}})
  assert.equal(receipt.proxy_created, count)
  const pages = await Promise.all([1,2].map(page =>
    request(base, search + '&page_size=1000&page=' + page,'GET',auth.access_token)))
  const ids = pages.flatMap(page => page.items.map(p => p.id))
  assert.equal(new Set(ids).size, count)
  const pending = request(base,route + '/batch-delete','POST',auth.access_token,{ids})
    .then(() => 'completed', () => 'connection closed')
  const deadline = Date.now() + 30000
  let left = count
  while (left === count && Date.now() < deadline) {
    left = (await request(base,search + '&page_size=1','GET',auth.access_token)).total
  }
  assert.ok(left > 0 && left < count, 'expected a partially committed batch before SIGKILL')
  docker('kill','--signal=KILL',container)
  assert.equal(await pending, 'connection closed')
  docker('start',container)
  const restarted = await address(container)
  const fresh = await request(restarted,'/api/v1/auth/login','POST',null,admin)
  const observed = await request(restarted,search + '&page_size=1','GET',fresh.access_token)
  assert.ok(observed.total > 0 && observed.total <= left)
  const replay = await request(restarted,route + '/batch-delete','POST',fresh.access_token,{ids})
  assert.deepEqual(replay.deleted_ids, ids)
  assert.equal(replay.skipped, null)
  assert.equal((await request(restarted,search + '&page_size=1','GET',fresh.access_token)).total,0)
  console.log('PASS in-flight SIGKILL after ' + (count - observed.total) + '/' + count + ' committed deletions; original sequence completed on retry')
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous, 'Pass the current image and a schema-0065 image')
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const origin = await site(containers, previous)
    const proxies = []
    for (const width of [1280,390]) {
      proxies.push({name:'Single ' + width, host:'single' + width + '.invalid', password:randomUUID()})
      proxies.push({name:'Batch ' + width, host:'batch' + width + '.invalid'})
    }
    const alias = randomUUID()
    proxies.push({name:'Bound', host:'bound.invalid', proxy_key:alias, fallback_mode:'proxy', backup_proxy_name:'Single 1280'})
    const accounts = [{name:'Direct account',platform:'openai',type:'apikey',credentials:{api_key:randomUUID()},proxy_key:alias}]
    const data = {proxies:proxies.map(p => ({protocol:'http',port:80,...p})),accounts}
    const receipt = await origin.call('admin/accounts/data','POST',{data})
    assert.ok(receipt.proxy_created === 5 && receipt.account_created === 1)
    const member = {email:'member@example.test',password:randomUUID()}
    await origin.call('admin/users','POST',member)
    const original = (await origin.call('admin/proxies','GET')).items
    const ids = Object.fromEntries(original.map(p => [p.name,p.id]))
    const oldBound = original.find(p => p.name === 'Bound')
    assert.equal(oldBound.backup_proxy_id, ids['Single 1280'])
    docker('exec',origin.id,'easyapi','backup','/data/before.sqlite')
    docker('stop',origin.id)
    const shared = ['--volumes-from',origin.id]
    const server = start(containers,image,shared)
    let base = await address(server)
    const get = path => request(base,path,'GET',origin.auth.access_token)
    assert.ok(isDeepStrictEqual((await get(route)).items,original))
    const ordinary = await request(base,'/api/v1/auth/login','POST',null,member)
    for (const width of [1280,390]) {
      const denied = await open(browser,base,ordinary,width)
      await denied.waitForURL(u => !u.pathname.startsWith('/admin'))
      await denied.close()
      const page = await open(browser,base,origin.auth,width)
      await usePage(page,width,ids)
      await page.close()
    }
    await request(base,route + '/' + ids.Bound,'DELETE',ordinary.access_token,undefined,403)
    await request(base,route + '/batch-delete','POST',ordinary.access_token,{ids:[ids.Bound]},403)
    docker('kill','--signal=KILL',server)
    docker('start',server)
    base = await address(server)
    assert.ok(isDeepStrictEqual((await get(route)).items,[oldBound]))
    const exported = await get(route + '/data')
    assert.equal(exported.proxies.length,1)
    assert.ok(!Object.hasOwn(exported.proxies[0],'backup_proxy_name'))
    docker('exec',server,'easyapi','backup','/data/after.sqlite')
    const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
    const mismatch = spawnSync('docker', ['run','--rm','--network','none','--read-only','--cap-drop=ALL',
      '--security-opt=no-new-privileges',...shared,'-e',key,previous,'restore','/data/after.sqlite','/data/incompatible'],
      {encoding:'utf8'})
    assert.equal(mismatch.status, 1)
    assert.ok(mismatch.stderr.includes('snapshot schema is newer than this binary'))
    docker('exec',server,'sh','-c','test ! -e /data/incompatible/easyapi.sqlite')
    for (const [name,tag] of [['after',image],['before',previous]]) {
      docker('run','--rm','--network','none','--read-only','--cap-drop=ALL','--security-opt=no-new-privileges',
        ...shared,'-e',key,tag,'restore','/data/' + name + '.sqlite','/data/' + name)
      const recovered = start(containers,tag,[...shared,'-e',key,'-e','EASYAPI_DATA_DIR=/data/' + name])
      const restored = await address(recovered)
      const auth = await request(restored,'/api/v1/auth/login','POST',null,origin.admin)
      const rows = (await request(restored,route,'GET',auth.access_token)).items
      assert.ok(isDeepStrictEqual(rows,name === 'after' ? [oldBound] : original))
      const linked = await request(restored,route + '/' + ids.Bound + '/accounts','GET',auth.access_token)
      assert.deepEqual(linked.map(a => a.name),['Direct account'])
      if (name === 'after') {
        const repeat = await request(restored,route + '/batch-delete','POST',auth.access_token,{ids:[ids['Single 1280'],ids.Bound]})
        assert.deepEqual(repeat.deleted_ids,[ids['Single 1280']])
        assert.equal(repeat.skipped[0].id,ids.Bound)
        const compact = '00000000000040008000000000000000'
        const grouped = '{0000-0000-0000-4000-8000-0000-0000-0000}'
        const urn = 'urn:uuid:00000000-0000-4000-8000-000000000000'
        const formats = await request(restored,route + '/batch-delete','POST',auth.access_token,
          {ids:[compact,grouped,urn,null]})
        assert.deepEqual(formats.deleted_ids,[compact,grouped])
        assert.deepEqual(formats.skipped.map(r => r.id),[urn,''])
        for (const [type, field] of [[null, 'IDs'], ['text/plain','iDS']]) {
          const headers = {Authorization:'Bearer ' + auth.access_token}
          if (type) headers['Content-Type'] = type
          const payload = new TextEncoder().encode(JSON.stringify({[field]:[compact]}))
          const response = await fetch(restored + route + '/batch-delete',{method:'POST',headers,body:payload})
          assert.equal(response.status,200)
          assert.deepEqual((await response.json()).data,{deleted_ids:[compact],skipped:null})
        }
        await interruptBatch(recovered,restored,auth,origin.admin)
      }
      docker('stop',recovered)
    }
    console.log('PASS original desktop/mobile single and mixed batch deletion, cancellation, access, account and backup bindings, SIGKILL, schema-0066 restore and schema-0065 rollback')
  } finally {
    try { await browser.close() } finally { for (const id of containers.reverse()) docker('rm','-f','-v',id) }
  }
}
main().catch(e => { console.error(e.message); process.exitCode = 1 })
