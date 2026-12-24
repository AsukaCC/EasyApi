// End-to-end test using two local images and an isolated, disposable database.
// node scripts/check-system-test-account.cjs <0475-image> [0476-image] [node-22-image]
const { randomBytes, randomUUID } = require('node:crypto')
const { spawnSync } = require('node:child_process')
const [oldImage, image = 'easyapi-easyapi:latest', runner = 'node:22-bookworm-slim'] = process.argv.slice(2)
if (!oldImage) throw Error('Specify an EasyApi image with migration 0475')
const volume = 'easyapi-system-test-' + randomUUID()
const password = randomBytes(32).toString('hex')

function docker(args, input) {
  const proc = spawnSync('docker', args, { input, timeout: 215000, encoding: 'utf8', windowsHide: true })
  if (proc.status !== 0) throw Error('Docker failed during ' + args[0])
  return proc.stdout.trim()
}

// Only this function runs with access to the synthetic volume.
async function verify(previous, password) {
  const assert = require('node:assert/strict')
  const { DatabaseSync } = require('node:sqlite')
  const { randomBytes } = require('node:crypto')
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
  let samples = 0
  const target = 'gpt-6.2-sol'
  const mock = require('node:http').createServer(async (req, res) => {
    for await (const _ of req) {}
    if (req.url.endsWith('/responses')) {
      res.writeHead(200, { 'content-type': 'text/event-stream' })
      const data = { type: 'response.completed', response: {
        model: target, status: 'completed', usage: { input_tokens: 11, output_tokens: 4, input_tokens_details: { cached_tokens: 3 } },
      } }
      return res.end('data: ' + JSON.stringify(data) + '\n\n')
    }
    if (req.url.endsWith('/models')) {
      res.writeHead(200, { 'content-type': 'application/json' })
      return res.end(JSON.stringify({ object: 'list', data: [{ id: target, object: 'model' }] }))
    }
    samples++
    res.writeHead(408, { 'content-type': 'application/json' })
    res.end(JSON.stringify({ error: { message: 'Request timeout' } }))
  })
  await new Promise(resolve => mock.listen(18887, '127.0.0.1', resolve))
  const site = 'http://127.0.0.1:8080'
  for (let i = 0; i < 180; i++) {
    if (await fetch(site + '/health').then(r => r.ok).catch(() => false)) break
    await wait(250)
  }
  const db = new DatabaseSync('/data/easyapi.sqlite')
  db.exec('PRAGMA busy_timeout=5000')
  assert.equal(db.prepare('SELECT max(version) AS v FROM _sqlx_migrations').get().v, previous ? 475 : 476)
  const prefix = '/api/v1/admin/'
  const owner = { email: 'admin@example.test', password }
  let token
  async function api(path, body, method = body ? 'POST' : 'GET', status = 200) {
    const res = await fetch(site + path, { method, headers: {
      'content-type': 'application/json', ...(token ? { authorization: 'Bearer ' + token } : {}),
    }, body: body ? JSON.stringify(body) : undefined, signal: AbortSignal.timeout(15000) })
    assert.equal(res.status, status, method + ' ' + path.split('?')[0] + ' returned ' + res.status)
    if (res.headers.get('content-type')?.startsWith('text/event-stream')) return res.text()
    return (await res.json()).data
  }
  if (previous) {
    await api('/setup/install', { admin: owner })
    await wait(1300)
  }
  const login = await api('/api/v1/auth/login', owner)
  token = login.access_token
  if (previous) {
    await api(prefix + 'users/' + login.user.id + '/balance', { balance: 100, operation: 'add' })
    const group = await api(prefix + 'groups', { name: 'Synthetic', platform: 'openai', rate_multiplier: 1 })
    const key = await api('/api/v1/keys', { name: 'Legacy monitor', group_id: group.id })
    const account = await api(prefix + 'accounts', { name: 'Synthetic', type: 'apikey', platform: 'openai',
      credentials: { base_url: 'http://127.0.0.1:18887', api_key: randomBytes(24).toString('hex') },
      group_ids: [group.id], concurrency: 4 })
    const page = prefix + 'accounts/' + account.id + '/model-fingerprint'
    const saved = await api(page + '/schedule', { enabled: true, tests_per_day: 1,
      options: { api_key_id: key.id, model_id: target, protocol: 'chat' } }, 'PUT')
    assert.equal(saved.options.api_key_id, key.id)
    db.prepare("UPDATE personal_keys SET expires_at='2020-01-01T00:00:00Z' WHERE id=?").run(key.id)
    db.exec('UPDATE model_fingerprint_schedules SET next_run_us=32503680000000000')
    console.log('0475 saved plan with expired personal key')
  } else {
    assert.equal(db.prepare('PRAGMA quick_check').get().quick_check, 'ok')
    assert.equal(db.prepare('SELECT count(*) n FROM system_test_account').get().n, 1)
    assert.equal(db.prepare("SELECT count(*) n FROM users WHERE id='system-test'").get().n, 0)
    const { account_id: id } = db.prepare('SELECT account_id FROM model_fingerprint_schedules').get()
    const root = prefix + 'accounts/' + id
    const page = root + '/model-fingerprint'
    const saved = await api(page + '/schedule')
    assert.equal(saved.enabled, true)
    assert.equal(saved.options.model_id, target)
    assert.ok(!('api_key_id' in saved.options))
    const wallet = () => db.prepare('SELECT recharge_balance,bonus_balance FROM wallet_balances WHERE user_id=?').get(login.user.id)
    const before = wallet()
    assert.ok(before)
    const text = await api(root + '/test', { model_id: target, prompt: 'SYNTHETIC_PROMPT_NOT_RECORDED' })
    assert.ok(text.includes('"system_test":true') && text.includes('"test_complete"'))
    const summary = await api(prefix + 'usage?scope=system&exact_total=true')
    assert.equal(summary.total, 1)
    const item = summary.items[0]
    assert.equal(item.user_id, 'system-test')
    assert.equal(item.test_purpose, 'connection')
    assert.equal(item.test_outcome, 'success')
    assert.equal(item.input_tokens, 8)
    assert.equal(item.output_tokens, 4)
    assert.equal(item.cache_read_tokens, 3)
    assert.equal(item.actual_cost, 0)
    assert.equal(item.api_key_id, null)
    assert.equal(item.upstream_response_model, target)
    assert.ok(!JSON.stringify(summary).includes('SYNTHETIC_PROMPT'))
    console.log('0476 upgraded, connection metered with no personal debit')
    // Move only the disposable plan's deadline. The application worker polls once a minute.
    db.exec('UPDATE model_fingerprint_schedules SET next_run_us=0')
    for (let i = 0; i < 170 && !samples; i++) await wait(500)
    assert.equal(samples, 1)
    await wait(1500)
    const job = await api(page)
    assert.equal(job.source, 'scheduled')
    assert.equal(job.system_test, true)
    assert.equal(job.error, 'timeout')
    assert.equal((await api(root)).fingerprint_cooldown.reason, 'timeout')
    const stats = await api(prefix + 'usage/stats?scope=system')
    assert.equal(stats.total_requests, 2)
    assert.equal(stats.total_actual_cost, 0)
    assert.equal((await api('/api/v1/usage?request_type=test')).total, 0)
    assert.deepEqual(wallet(), before)
    console.log('scheduled attribution ignored the expired key, cooldown held')
    db.prepare("UPDATE users SET role='user' WHERE id=?").run(login.user.id)
    db.exec('UPDATE upstream_account_data SET fingerprint_cooldown_until_us=1, fingerprint_recheck_us=1')
    db.exec('UPDATE model_fingerprint_schedules SET next_run_us=0')
    const role = await fetch(site + page, { method: 'POST', headers: { authorization: 'Bearer ' + token,
      'content-type': 'application/json' }, body: JSON.stringify({ model_id: target }) })
    assert.ok([401, 403].includes(role.status))
    for (let i = 0; i < 60; i++) {
      if (db.prepare('SELECT fingerprint_cooldown_until_us d FROM upstream_account_data').get().d == null) break
      await wait(500)
    }
    assert.equal(db.prepare('SELECT fingerprint_cooldown_until_us d FROM upstream_account_data').get().d, null)
    await wait(65000)
    assert.equal(samples, 1)
    assert.equal(db.prepare('SELECT count(*) n FROM system_test_requests').get().n, 2)
    assert.equal(db.prepare('SELECT count(*) n FROM wallet_usage_debits').get().n, 0)
    assert.equal(db.prepare('PRAGMA foreign_key_check').all().length, 0)
    assert.deepEqual(wallet(), before)
    console.log('inactive permissions blocked manual, cooldown and scheduled requests')
  }
  db.close()
  mock.close()
  console.log('OK')
}

let app
try {
  docker(['volume', 'create', volume])
  for (const previous of [true, false]) {
    app = docker(['run', '--rm', '-d', '--network', 'none', '-v', volume + ':/data',
      '--tmpfs', '/var/lib/easyapi-runtime:rw,exec,uid=10001,gid=10001,mode=0700',
      '-e', 'SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS=true', '-e', 'SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP=true',
      '-e', 'SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS=127.0.0.1', '-e', 'EASYAPI_OPENAI_ORIGIN=http://127.0.0.1:18887',
      previous ? oldImage : image])
    const input = '(' + verify.toString() + ')(' + previous + ',' + JSON.stringify(password) + ')' +
      '.catch(e=>{console.log("FAILED",e.message.slice(0,140),e.stack.match(/stdin\\]:\\d+/)?.[0]);process.exit(0)})'
    const result = docker(['run', '--rm', '-i', '--network', 'container:' + app, '--user', '10001:10001',
      '-v', volume + ':/data', runner, 'node', '--no-warnings', '-'], input)
    console.log(result)
    if (!result.endsWith('OK')) throw Error('Verification failed')
    docker(['stop', '--time', '3', app])
    app = undefined
  }
} finally {
  if (app) docker(['stop', '--time', '3', app])
  docker(['volume', 'rm', volume])
}
