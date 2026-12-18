// Disposable site and synthetic credentials only. The origin is isolated on loopback.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { address, docker, request, site } = require('./local-proxy-site.cjs')
const containers = []
const origin = 'http://127.0.0.1:19096'
const model = 'gpt-6.2-sol'
let stage = 'install'

async function run(image) {
  assert.ok(image)
  const gateway = await site(containers, image, ['--volume', '/data', '-e', 'EASYAPI_PAID_MESSAGES=1',
    '-e', `EASYAPI_OPENAI_ORIGIN=${origin}`])
  let base = gateway.base
  const user = { email: 'reader@example.test', password: randomUUID() }
  await gateway.call('admin/users', 'POST', { ...user, balance: 1, balance_type: 'recharge' })
  const group = await gateway.call('admin/groups', 'POST', { name: 'Lifecycle' })
  assert.equal(group.platform, 'openai')
  const account = await gateway.call('admin/accounts', 'POST', {
    name: 'Loopback', platform: 'openai', type: 'apikey', concurrency: 1, priority: 3,
    group_ids: [group.id], credentials: { api_key: randomUUID(), base_url: origin, model_mapping: { [model]: model } }
  })
  const member = await request(base, '/api/v1/auth/login', 'POST', null, user)
  const owned = (route, method = 'GET', body, status) => request(base, '/api/v1/' + route, method, member.access_token, body, status)
  const key = await owned('keys', 'POST', { group_id: group.id, name: 'Transient', quota: 1, rate_limit_5h: 1 })
  const visible = async () => assert.ok((await request(base, '/v1/models', 'GET', key.key)).some(r => r.id === model))
  const toggle = async status => assert.equal((await owned('keys/' + key.id, 'PUT', { status })).status, status)
  const denied = async () => {
    await request(base, '/v1/models', 'GET', key.key, undefined, 401)
    await request(base, '/v1/responses', 'POST', key.key,
      { model, input: 'OK', reasoning: { effort: 'low' }, stream: true, store: false }, 401)
  }
  stage = 'permissions'
  await visible()
  const root = 'admin/accounts/'
  const edit = { account_ids: [account.id], priority: 17 }
  const read = () => gateway.call(root + account.id, 'GET')
  await owned(root + account.id, 'GET', undefined, 403)
  await owned(root + 'bulk-update', 'POST', edit, 403)
  assert.equal((await read()).priority, 3)
  console.log('PASS member cannot read or update the upstream account')
  stage = 'archived fields'
  for (const field of ['protocol_rules', 'account_mode', 'api_protocol']) {
    await request(base, '/api/v1/' + root + 'bulk-update', 'POST', gateway.auth.access_token,
      { ...edit, credentials: { [field]: field === 'protocol_rules' ? [] : 'zen' } }, 400)
    assert.equal((await read()).priority, 3)
  }
  console.log('PASS retired fields cannot cause a partial update')
  stage = 'disable'
  await toggle('inactive')
  await denied()
  console.log('PASS disabled key rejected by models and Responses')
  stage = 'restart'
  docker('restart', gateway.id)
  base = await address(gateway.id)
  await denied()
  await toggle('active')
  await visible()
  console.log('PASS revocation survives restart, reactivation restores the model')
  stage = 'accounting'
  const details = await owned('keys/' + key.id)
  assert.equal(details.quota_used, 0)
  assert.equal(details.usage_5h, 0)
  assert.equal((await owned('usage')).total, 0)
  assert.equal((await owned('auth/me')).recharge_balance, 1)
  console.log('PASS no usage or wallet and quota charges')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL', stage, error.name, error.stack?.match(/check-openai-key-lifecycle.cjs:(\d+)/)?.[1])
  process.exitCode = 1
}).finally(() => { for (const id of containers.reverse()) docker('rm', '-fv', id) })
