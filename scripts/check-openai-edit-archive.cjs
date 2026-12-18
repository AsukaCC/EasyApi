// Exercise the original admin edit APIs against a disposable, synthetic installation.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
let stage = 'install'
async function run(image) {
  assert.ok(image)
  const { base, auth, call } = await site(containers, image)
  const root = 'admin/accounts'
  const proxy = { name: 'test', host: 'proxy.invalid', protocol: 'http', port: 80, proxy_key: randomUUID() }
  const accounts = ['single', 'batch', 'linked'].map(name => ({
    name, platform: 'openai', type: 'apikey',
    credentials: { base_url: 'https://relay.invalid/v1', api_key: randomUUID() },
    extra: {
      opencode_go_usage_snapshot: { status: 'ok', last_attempt_at: '2025-01-01T00:00:00Z' }
    },
    ...(name === 'linked' ? { proxy_key: proxy.proxy_key } : {})
  }))
  stage = 'import'
  const receipt = await call(root + '/data', 'POST', { data: { proxies: [proxy], accounts } })
  assert.equal(receipt.account_created, 3)
  const ids = Object.fromEntries((await call(root, 'GET')).items.map(a => [a.name, a.id]))
  const proxyId = (await call('admin/proxies', 'GET')).items[0].id
  const read = async name => (await call(root + '/data?ids=' + ids[name], 'GET')).accounts[0]
  async function check(name) {
    const row = await read(name)
    const original = accounts.find(a => a.name === name)
    assert.deepEqual(row.extra.opencode_go_usage_snapshot, original.extra.opencode_go_usage_snapshot)
    assert.ok(row.credentials.api_key === original.credentials.api_key)
  }
  stage = 'backup before edit'
  for (const { name } of accounts) await check(name)
  stage = 'single'
  await call(root + '/' + ids.single, 'PUT', { proxy_id: proxyId })
  await check('single')
  console.log('PASS single proxy change preserves archived snapshots')
  stage = 'batch'
  await call(root + '/bulk-update', 'POST', { account_ids: [ids.batch], proxy_id: proxyId,
    credentials: { model_mapping: { alias: 'gpt-6.2-sol' } } })
  await check('batch')
  assert.equal((await read('batch')).credentials.model_mapping.alias, 'gpt-6.2-sol')
  console.log('PASS bulk proxy and model edits preserve archived snapshots')
  stage = 'linked proxy'
  await call('admin/proxies/' + proxyId, 'PUT', { host: 'edited.invalid' })
  await check('linked')
  console.log('PASS proxy update keeps the previously linked account archive')
  stage = 'retired write'
  for (const field of ['protocol_rules', 'account_mode', 'api_protocol']) {
    await request(base, '/api/v1/' + root + '/bulk-update', 'POST', auth.access_token,
      { account_ids: [ids.batch], priority: 17, credentials: { [field]: field === 'protocol_rules' ? [] : 'zen' } }, 400)
  }
  assert.notEqual((await call(root + '/' + ids.batch, 'GET')).priority, 17)
  console.log('PASS retired protocol writes rejected atomically')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL', stage, error.name, error.stack?.match(/check-openai-edit-archive.cjs:(\d+)/)?.[1])
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
