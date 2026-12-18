// Two independent installations, synthetic credentials and backups kept only in memory.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
const route = 'admin/accounts/data'
async function run(image) {
  assert.ok(image)
  const source = await site(containers, image)
  const rows = []
  for (const [n, header] of [{}, { type: 'easysub2api-data', version: 0 },
    { type: 'sub2api-data', version: 1 }, { type: 'sub2api-bundle', version: 1 }].entries()) {
    const proxy = { name: 'fixture-' + n, protocol: 'http', host: 'fixture.invalid', port: 8100 + n,
      proxy_key: randomUUID(), username: randomUUID(), password: randomUUID(),
      status: n === 2 ? 'disabled' : 'expired', expires_at: 1 }
    const row = { name: 'sample-' + n, platform: 'openai', type: 'apikey',
      credentials: { api_key: randomUUID(), vendor: { flag: n } }, extra: { VendorField: n },
      rate_multiplier: 0.3756, priority: n + 1, concurrency: 3, auto_pause_on_expired: true,
      expires_at: 2000000000, ...(n > 1 ? { proxy_key: proxy.proxy_key } : {}) }
    const data = { ...header, skipped_shadows: 1, proxies: n > 1 ? [proxy] : [], accounts: [row] }
    const body = { data, skip_default_group_bind: true }
    const preview = await source.call(route + '/preflight', 'POST', body)
    assert.equal(preview.result.account_created, 1)
    const applied = await source.call(route, 'POST', body)
    assert.equal(applied.account_created, 1)
    assert.equal(applied.account_failed, 0)
    rows.push({ row, proxy })
  }
  console.log('PASS headerless, three legacy types, empty proxies and skipped shadows')
  for (const header of [{ version: 2 }, { type: 'invalid' }]) {
    const body = { data: { ...header, proxies: [], accounts: [{ ...rows[0].row, name: 'rejected' }] } }
    for (const suffix of ['/preflight', '']) {
      await request(source.base, '/api/v1/' + route + suffix, 'POST', source.auth.access_token, body, 400)
    }
  }
  const pack = await source.call(route, 'GET')
  assert.equal(pack.accounts.length, 4)
  assert.equal(pack.proxies.length, 2)
  console.log('PASS unsupported types and versions rejected without changes')
  function verify(data) {
    assert.equal(data.accounts.length, 4)
    assert.equal(data.proxies.length, 2)
    for (const { row, proxy } of rows) {
      const saved = data.accounts.find(x => x.name === row.name)
      assert.ok(saved)
      for (const field of ['platform', 'type', 'rate_multiplier', 'priority', 'concurrency', 'auto_pause_on_expired', 'expires_at']) {
        assert.equal(saved[field], row[field])
      }
      assert.ok(saved.credentials.api_key === row.credentials.api_key)
      assert.equal(saved.credentials.vendor.flag, row.credentials.vendor.flag)
      assert.equal(saved.extra.VendorField, row.extra.VendorField)
      if (!row.proxy_key) { assert.ok(!saved.proxy_key); continue }
      const linked = data.proxies.find(x => x.proxy_key === saved.proxy_key)
      assert.ok(linked && linked.name === proxy.name && linked.username === proxy.username && linked.password === proxy.password)
      assert.equal(linked.status, 'inactive')
      assert.equal(linked.expires_at, proxy.expires_at)
    }
  }
  verify(pack)
  console.log('PASS disabled and expired proxy bindings, credential and billing fields')
  const target = await site(containers, image)
  const applied = await target.call(route, 'POST', { data: pack })
  assert.equal(applied.account_created, 4)
  assert.equal(applied.proxy_created, 2)
  verify(await target.call(route, 'GET'))
  console.log('PASS round trip on independent installation')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL formats', error.stack?.match(/check-openai-backup-formats.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
