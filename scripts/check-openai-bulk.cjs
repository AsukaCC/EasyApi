// Run only on disposable installations. Never print request or backup data.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  const { base, call, auth, id: container } = await site(containers, image)
  const path = 'admin/accounts'
  const bulk = path + '/bulk-update'
  const accounts = ['openai', 'anthropic'].map(platform => ({
    name: platform, platform, type: 'apikey', credentials: { api_key: randomUUID() }
  }))
  const receipt = await call(path + '/data', 'POST', { data: { accounts, proxies: [] } })
  assert.equal(receipt.account_created, 2)
  const listed = await call(path, 'GET')
  assert.equal(listed.items.length, 1)
  const id = listed.items[0].id
  const read = () => call(`${path}/${id}`, 'GET')
  const before = await read()
  await call(bulk, 'POST', { account_ids: [id], load_factor: 0 })
  await call(bulk, 'POST', { account_ids: [id], load_factor: -1 })
  assert.ok(JSON.stringify(await read()) === JSON.stringify(before))
  console.log('PASS nonpositive load has no side effects')
  await call(bulk, 'POST', { account_ids: [id], load_factor: 0, priority: 7 })
  assert.equal((await read()).priority, 7)
  console.log('PASS valid fields in a combined edit persist')
  const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
  const archived = docker('run', '--rm', '--network', 'none', '--user', '10001:10001', '--volumes-from', container + ':ro',
    node, 'node', '--disable-warning=ExperimentalWarning', '-e', `
      const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite', { readOnly: true })
      console.log(db.prepare("SELECT id FROM upstream_accounts WHERE platform='anthropic'").get().id)
      db.close()
    `)
  assert.match(archived, /^[a-f0-9-]{36}$/)
  const original = await read()
  await request(base, '/api/v1/' + bulk, 'POST', auth.access_token, {
    account_ids: [id, archived], priority: 11, credentials: { model_mapping: { 'client': 'target' } }
  }, 404)
  assert.ok(JSON.stringify(await read()) === JSON.stringify(original))
  const backup = await call(path + '/data?ids=' + archived, 'GET')
  assert.equal(backup.accounts.length, 1)
  assert.ok(backup.accounts[0].credentials.api_key === accounts[1].credentials.api_key)
  assert.ok(!backup.accounts[0].credentials.model_mapping)
  console.log('PASS mixed credential edits are rejected atomically')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL bulk edit', error.stack?.match(/check-openai-bulk.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
