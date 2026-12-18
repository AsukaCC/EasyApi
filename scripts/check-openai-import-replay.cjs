// Compare dry run and commit on an isolated site. Keep all synthetic credentials in memory.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { isDeepStrictEqual } = require('node:util')
const { site, docker, address, request } = require('./local-proxy-site.cjs')
const containers = []
async function run(image) {
  assert.ok(image)
  const install = await site(containers, image)
  let { base, auth } = install
  const route = '/api/v1/admin/accounts/data'
  const bundle = randomUUID()
  const reference = randomUUID()
  const entry = (platform, proxy = reference) => ({ NaMe: platform, PLATFORM: platform,
    Type: 'apikey', Proxy_KEY: proxy, CrEdEnTiAlS: { api_key: randomUUID() } })
  const payload = { skip_default_group_bind: true, data: { type: 'sub2api-bundle', version: 1,
    proxies: [{ pRoXy_KeY: reference, PROTOcol: 'http', PORT: 80, hOsT: 'fixture.invalid' }],
    accounts: [entry('openai'), entry('gemini'), entry('gemini', randomUUID())] } }
  const submit = async (preview, body = payload, status = 200, key = bundle) => {
    const response = await fetch(base + route + (preview ? '/preflight' : ''), {
      method: 'POST', headers: { 'content-type': 'application/json', 'idempotency-key': key,
        authorization: 'Bearer ' + auth.access_token }, body: JSON.stringify(body)
    })
    assert.equal(response.status, status)
    const text = await response.text()
    assert.ok(!text.includes(reference))
    for (const row of payload.data.accounts) assert.ok(!text.includes(row.CrEdEnTiAlS.api_key))
    return JSON.parse(text).data
  }
  const counts = () => {
    const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
    const out = docker('run', '--rm', '--network', 'none', '--user', '10001:10001', '--volumes-from', install.id + ':ro',
      node, 'node', '--disable-warning=ExperimentalWarning', '-e', `
        const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite', { readOnly: true })
        console.log(JSON.stringify(['upstream_accounts','upstream_proxies','account_import_origins','account_import_receipts']
          .map(t => db.prepare('SELECT count(*) AS n FROM ' + t).get().n)))
        db.close()`)
    return JSON.parse(out)
  }
  const first = await submit(true)
  assert.equal(first.preflight, true)
  assert.equal(first.would_replay, false)
  assert.equal(first.result.proxy_created, 1)
  assert.equal(first.result.account_created, 2)
  assert.equal(first.result.account_failed, 1)
  assert.equal(first.result.errors[0].name, '#3')
  assert.deepEqual(counts(), [0, 0, 0, 0])
  console.log('PASS mixed legacy backup preview without writes')
  const applied = await submit(false)
  assert.ok(isDeepStrictEqual(first.result, applied))
  assert.deepEqual(counts(), [2, 1, 0, 1])
  const list = await install.call('admin/accounts', 'GET')
  assert.equal(list.items.length, 1)
  assert.equal(list.items[0].platform, 'openai')
  console.log('PASS partial import, archived row isolated')
  const changed = structuredClone(payload)
  changed.data.accounts[0].NaMe = 'changed'
  const ambiguous = structuredClone(payload)
  ambiguous.data.accounts[0].name = 'duplicate spelling'
  const fresh = randomUUID()
  for (const preview of [true, false]) {
    await submit(preview, changed, 409)
    await submit(preview, ambiguous, 400, fresh)
  }
  assert.deepEqual(counts(), [2, 1, 0, 1])
  console.log('PASS conflicting replay and ambiguous fields leave no writes')
  docker('kill', '--signal=KILL', install.id)
  docker('start', install.id)
  base = await address(install.id)
  auth = await request(base, '/api/v1/auth/login', 'POST', null, install.admin)
  const again = await submit(true)
  assert.equal(again.would_replay, true)
  assert.ok(isDeepStrictEqual(again.result, applied))
  assert.ok(isDeepStrictEqual(await submit(false), applied))
  assert.deepEqual(counts(), [2, 1, 0, 1])
  console.log('PASS durable receipt and unchanged counts after SIGKILL')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL import replay', error.stack?.match(/check-openai-import-replay.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
