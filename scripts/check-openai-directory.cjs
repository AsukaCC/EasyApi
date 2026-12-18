// Use a disposable site with synthetic OpenAI accounts. Never contact the configured endpoints.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, address, request } = require('./local-proxy-site.cjs')
const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
const containers = []
let step = 'install'
async function run(image) {
  assert.ok(image)
  const { id, admin, call } = await site(containers, image)
  const endpoints = ['https://ollama.com/v1', 'https://opencode.ai/zen/go/v1']
  const accounts = endpoints.map((base_url, index) => ({
    name: `endpoint-${index}`, platform: 'openai', type: 'apikey',
    credentials: { base_url, api_key: randomUUID(), model_mapping: { 'relay-alias': 'gpt-6.2-sol' } }
  }))
  const root = 'admin/accounts'
  const imported = await call(root + '/data', 'POST', { data: { proxies: [], accounts } })
  assert.equal(imported.account_created, accounts.length)
  const check = async get => {
    const page = await get(root)
    assert.equal(page.total, 2)
    assert.equal(page.items.length, 2)
    assert.equal(new Set(page.items.map(row => row.name)).size, 2)
    for (const item of page.items) {
      const expected = accounts.find(a => a.name === item.name)
      for (const row of [item, await get(root + '/' + item.id)]) {
        assert.equal(row.platform, 'openai')
        assert.equal(row.credentials.base_url, expected.credentials.base_url)
        assert.equal(row.credentials.model_mapping['relay-alias'], 'gpt-6.2-sol')
        assert(!Object.hasOwn(row.credentials, 'api_key'))
        for (const key of ['ollama_cloud_usage', 'opencode_go_usage', 'grok_model_diagnostics']) {
          assert(!Object.hasOwn(row, key))
        }
      }
    }
  }
  step = 'custom endpoint projection'
  await check(route => call(route, 'GET'))
  console.log('PASS OpenAI list and details retain custom endpoints and aliases only')
  step = 'stale index fixture'
  docker('stop', id)
  const snapshot = write => docker('run', '--rm', '--network', 'none', '--user', '10001:10001',
    '--volumes-from', id + (write ? ':rw' : ':ro'), node, 'node', '--disable-warning=ExperimentalWarning', '-e', `
      const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite', { readOnly: ${!write} })
      if (${write}) {
        const changed = db.prepare('UPDATE upstream_account_data SET ollama_usage_group=?,opencode_usage_group=?')
          .run('a'.repeat(64), 'b'.repeat(64)).changes
        if (changed !== 2) throw new Error('Unexpected account count')
      }
      const rows = db.prepare('SELECT account_id,ollama_usage_group,opencode_usage_group,envelope FROM upstream_account_data ORDER BY account_id').all()
      if (db.prepare('SELECT count(*) n FROM message_calls').get().n !== 0) throw new Error('Unexpected call')
      console.log(require('node:crypto').createHash('sha256').update(JSON.stringify(rows)).digest('hex'))
      db.close()`)
  const before = snapshot(true)
  assert.match(before, /^[a-f0-9]{64}$/)
  docker('start', id)
  step = 'restart and login'
  const restored = await address(id)
  const login = await request(restored, '/api/v1/auth/login', 'POST', null, admin)
  const get = route => request(restored, '/api/v1/' + route, 'GET', login.access_token)
  step = 'directory after restart'
  await check(get)
  console.log('PASS stale indexes do not block list and detail reads after restart')
  step = 'archive readback'
  docker('stop', id)
  assert.equal(snapshot(false), before)
  console.log('PASS archived indexes and sealed credentials unchanged with no model calls')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL', step, error.name, error.stack?.match(/check-openai-directory.cjs:(\d+)/)?.[1])
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
