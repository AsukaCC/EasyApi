// Only use a fresh anonymous Docker volume. No host database or credentials.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, address, request } = require('./local-proxy-site.cjs')
const containers = []
const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
const path = 'admin/subscriptions'

async function run(image) {
  const { id, base, admin, call } = await site(containers, image)
  const create = name => call('admin/groups', 'POST', { name, subscription_type: 'subscription' })
  const next = await create('New grants')
  const cases = []
  for (const [index, platform] of ['OpenAI', 'OPENAI', 'composite'].entries()) {
    const group = await create(`Archive ${index}`)
    const owner = await call('admin/users', 'POST', { email: `member${index}@example.test`, password: randomUUID() })
    const grant = { user_id: owner.id, group_id: group.id, validity_days: 7 }
    const current = await call(path + '/assign', 'POST', grant)
    assert.equal(current.activation_status, 'active')
    cases.push({ platform, grant, current: current.subscription })
  }
  docker('stop', id)
  docker('run', '--rm', '--network', 'none', '--user', '10001:10001', '--volumes-from', id,
    node, 'node', '--disable-warning=ExperimentalWarning', '-e', `
      const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite')
      const update = db.prepare('UPDATE groups SET platform=? WHERE id=?')
      for (const [platform, group] of JSON.parse(process.argv[1])) {
        if (update.run(platform,group).changes !== 1) throw new Error('missing fixture group')
      }
      db.close()
    `, JSON.stringify(cases.map(({ platform, grant }) => [platform, grant.group_id])))
  docker('start', id)
  const restored = await address(id)
  const auth = await request(restored, '/api/v1/auth/login', 'POST', null, admin)
  const access = (route, method, body, expected) => request(restored, '/api/v1/' + route, method, auth.access_token, body, expected)
  const status = await access('admin/compliance', 'GET')
  await access('admin/compliance/accept', 'POST', { phrase: status.ack_phrase_en })
  for (const { platform, grant, current } of cases) {
    await access('admin/groups/' + grant.group_id, 'GET', undefined, 404)
    const input = { ...grant, group_id: next.id }
    const result = await access(path + '/assign', 'POST', input)
    if (platform === 'composite') {
      assert.equal(result.activation_status, 'active')
      console.log('PASS archived composite does not block OpenAI')
    } else {
      assert.equal(result.activation_status, 'pending')
      const pending = result.pending_subscription
      assert.equal(pending.blocked_by_subscription_id, current.ID)
      assert.equal(pending.expected_activation_at, current.ExpiresAt)
      await access(path + '/assign', 'POST', input, 409)
      console.log('PASS archived term keeps original blocker and expiration', platform)
    }
  }
}
run(process.argv[2]).catch(error => {
  console.error('FAIL isolated subscription check', error.stack?.match(/check-openai-terms.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
