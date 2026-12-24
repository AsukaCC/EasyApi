// A disposable account, isolated network, and a fresh Docker volume. No real upstream.
// node scripts/check-fingerprint-cooldown.cjs [application-image] [node-22-image] [--stall]
const { randomUUID } = require('node:crypto')
const { spawnSync } = require('node:child_process')
const cases = require('../src/modeltrace/parity.json')

function docker(args, input) {
  const result = spawnSync('docker', args, { input, encoding: 'utf8', windowsHide: true, timeout: 240000 })
  if (result.status !== 0) throw Error('Docker ' + args[0] + ' failed')
  return result.stdout.trim()
}

// Executed inside the helper container in the application's network namespace.
async function exercise(samples, expectedModel, stall) {
  const assert = require('node:assert/strict')
  const { randomBytes } = require('node:crypto')
  const { DatabaseSync } = require('node:sqlite')
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
  const secret = () => randomBytes(24).toString('hex')
  const target = 'gpt-6.2-sol'
  let token
  let probes = 0
  let forwarded = 0
  const mock = require('node:http').createServer(async (req, res) => {
    for await (const _ of req) { /* discard requests */ }
    const reply = (data, status = 200) => {
      res.writeHead(status, { 'Content-Type': 'application/json' })
      res.end(JSON.stringify(data))
    }
    if (req.url.endsWith('/models')) return reply({ object: 'list', data: [{ id: target, object: 'model' }] })
    if (req.url.endsWith('/chat/completions')) {
      const sample = samples[probes++]
      if (!sample && stall) {
        // A response that never finishes must hit the real per-sample timeout.
        res.writeHead(200, { 'Content-Type': 'application/json' })
        res.write('{')
        return
      }
      if (!sample) return reply({ error: { message: 'Gateway Timeout' } }, 504)
      return reply({ model: target, choices: [{ message: { role: 'assistant', content: sample } }],
        usage: { prompt_tokens: 100, completion_tokens: 300 } })
    }
    forwarded++
    if (req.url.endsWith('/responses')) {
      return reply({ id: 'resp_local_' + forwarded, object: 'response', model: target, status: 'completed',
        output: [], usage: { input_tokens: 10, output_tokens: 2, total_tokens: 12 } })
    }
    reply({ error: { message: 'Unexpected endpoint' } }, 400)
  })
  await new Promise(resolve => mock.listen(18887, '127.0.0.1', resolve))
  async function api(path, body, expected = 200, auth = token) {
    const response = await fetch('http://127.0.0.1:8080' + path, {
      method: body ? 'POST' : 'GET',
      headers: { 'content-type': 'application/json', 'idempotency-key': secret(),
        ...(auth ? { authorization: 'Bearer ' + auth } : {}) },
      body: body ? JSON.stringify(body) : undefined,
      signal: AbortSignal.timeout(25000),
    })
    const doc = await response.json().catch(() => ({}))
    if (response.status !== expected) {
      const reason = /^[A-Z_]+$/.test(doc.reason) ? doc.reason : ''
      throw Error(path.split('?')[0].replace(/[a-f\d-]{32,}/g, 'id') + ' returned ' + response.status + ' ' + reason)
    }
    return doc.data ?? doc
  }
  for (let i = 0; i < 300; i++) {
    if (await fetch('http://127.0.0.1:8080/health').then(r => r.ok).catch(() => false)) break
    await wait(250)
  }
  const admin = { email: 'monitor@example.test', password: secret() }
  await api('/setup/install', { admin })
  await wait(1200)
  const login = await api('/api/v1/auth/login', admin)
  token = login.access_token
  const prefix = '/api/v1/admin/'
  await api(prefix + 'users/' + login.user.id + '/balance', { balance: 100, operation: 'add' })
  const group = await api(prefix + 'groups', { name: 'Attribution', platform: 'openai', rate_multiplier: 1 })
  const account = await api(prefix + 'accounts', { name: 'Sample', type: 'apikey', platform: 'openai',
    credentials: { base_url: 'http://127.0.0.1:18887', api_key: secret() }, group_ids: [group.id], concurrency: 4 })
  const key = await api('/api/v1/keys', { name: 'Sample', group_id: group.id })
  const root = prefix + 'accounts/' + account.id
  const fingerprint = root + '/model-fingerprint'
  const options = { model_id: target, protocol: 'chat' }
  const db = new DatabaseSync('/data/easyapi.sqlite')
  db.exec('PRAGMA busy_timeout=5000')
  function expire() {
    // Advance just this synthetic deadline, never the system clock or a deployed database.
    const change = db.prepare('UPDATE upstream_account_data SET fingerprint_cooldown_until_us=1, fingerprint_recheck_us=1 WHERE account_id=? AND fingerprint_cooldown_until_us IS NOT NULL AND fingerprint_retest_id IS NULL')
      .run(account.id)
    assert.equal(change.changes, 1)
  }
  async function completed(previous) {
    for (let i = 0; i < (stall ? 260 : 160); i++) {
      await wait(500)
      const result = await api(fingerprint)
      if (result.id !== previous && !['running', 'queued', 'waiting'].includes(result.status)) {
        console.log('test', result.source, result.status, result.error || result.result?.decision, 'samples', probes)
        return result
      }
    }
    throw Error('Waiting for the test timed out')
  }
  async function held(reason, last) {
    const row = await api(root)
    assert.equal(row.fingerprint_cooldown?.reason, reason)
    assert.equal(Date.parse(row.fingerprint_cooldown.until) - Date.parse(last.finished_at), 86400000)
    assert.equal(row.schedulable, false)
    const pool = await api(prefix + 'accounts/monitor')
    assert.equal(pool.cooldown, 1)
    assert.equal(pool.available, 0)
    await api(root + '/test', { model_id: target }, 409)
    await api(fingerprint, options, 409)
    assert.equal((await api(prefix + 'accounts?status=cooldown')).total, 1)
    assert.equal((await api(prefix + 'accounts?status=active')).total, 0)
    assert.equal((await api(prefix + 'accounts?status=unschedulable')).total, 0)
  }
  // Reuse a real conversation affinity key across all three dispatch attempts.
  const conversation = { model: target, input: 'test', max_output_tokens: 256, stream: false, prompt_cache_key: secret() }
  const dispatch = status => api('/v1/responses', conversation, status, key.key)
  assert.equal((await dispatch(200)).status, 'completed')
  assert.equal(forwarded, 1)
  await api(fingerprint + '/models')
  assert.equal((await dispatch(200)).status, 'completed')
  assert.equal(forwarded, 2)
  const balances = () => db.prepare(`SELECT recharge_balance, bonus_balance,
      (SELECT count(*) FROM wallet_usage_debits) AS debits,
      (SELECT quota_used FROM personal_keys WHERE id=?) AS used
    FROM wallet_balances WHERE user_id=?`).get(key.id, login.user.id)
  const previous = balances()
  assert.ok(previous)
  const started = await api(fingerprint, options)
  assert.equal(started.status, 'queued')
  assert.equal(started.system_test, true)
  assert.equal(started.user_id, 'system-test')
  assert.ok(!('api_key_id' in started))
  assert.ok(!('operator_id' in started))
  const first = await completed()
  assert.equal(first.result?.decision, 'accept')
  assert.equal(first.result?.accepted_model, expectedModel)
  assert.notEqual(first.result?.accepted_model, target)
  await held('mismatch', first)
  await dispatch(503)
  assert.equal(forwarded, 2)
  assert.equal(probes, 3)
  expire()
  if (stall) {
    for (let i = 0; i < 60 && probes === 3; i++) await wait(500)
    assert.equal(probes, 4)
    const pending = await api(root)
    assert.equal(pending.fingerprint_cooldown?.retesting, true)
    assert.equal(pending.schedulable, false)
    await api(root + '/test', { model_id: target }, 409)
    await api(fingerprint, options, 409)
    await dispatch(503)
    assert.equal(forwarded, 2)
  }
  const second = await completed(first.id)
  assert.equal(second.source, 'cooldown')
  assert.equal(second.model, target)
  assert.equal(second.error, 'timeout')
  await held('timeout', second)
  assert.equal(probes, 4)
  expire()
  const third = await completed(second.id)
  assert.equal(third.source, 'cooldown')
  assert.equal(third.result?.decision, 'reject')
  assert.equal(probes, 7)
  const row = await api(root)
  assert.equal(row.fingerprint_cooldown, undefined)
  assert.equal(row.schedulable, true)
  assert.equal((await api(prefix + 'accounts/monitor')).available, 1)
  assert.equal((await api(fingerprint + '/history')).total, 3)
  assert.equal((await api(prefix + 'accounts?status=active')).total, 1)
  assert.equal((await api(prefix + 'accounts?status=cooldown')).total, 0)
  const receipts = db.prepare(`SELECT count(*) AS n, count(DISTINCT request_id) AS requests,
      count(measured_us) AS recorded, sum(outcome='timeout') AS timeouts,
      sum(input_tokens) AS inputs,sum(output_tokens) AS outputs
    FROM system_test_requests WHERE account_id=? AND actor_id='system-test' AND purpose='fingerprint'`).get(account.id)
  assert.deepEqual({ ...receipts }, { n: 7, requests: 7, recorded: 7, timeouts: 1, inputs: 600, outputs: 1800 })
  assert.deepEqual(balances(), previous)
  assert.equal(db.prepare('SELECT count(*) AS n FROM message_calls WHERE account_id=? AND fingerprint_request_id IS NOT NULL').get(account.id).n, 0)
  const tests = await api(prefix + 'usage?scope=system&request_type=test&exact_total=true&account_id=' + account.id)
  assert.equal(tests.total, 7)
  assert.equal(tests.items.length, 7)
  assert.equal(tests.items.every(row => row.system_test && row.user_id === 'system-test' && !row.api_key_id &&
    row.actual_cost === 0 && row.test_purpose === 'fingerprint'), true)
  assert.equal((await api('/api/v1/usage?request_type=test')).total, 0)
  assert.equal((await api(prefix + 'usage?scope=admin&request_type=test')).total, 0)
  assert.equal(db.prepare(`SELECT count(*) AS n FROM upstream_account_data
    WHERE account_id=? AND (fingerprint_recheck_us IS NOT NULL OR fingerprint_retest_id IS NOT NULL
      OR fingerprint_retest_options IS NOT NULL OR fingerprint_cooldown_reason IS NOT NULL
      OR fingerprint_cooldown_until_us IS NOT NULL)`).get(account.id).n, 0)
  // Client-supplied labels never select the internal principal or suppress billing.
  conversation.metadata = { system_test: 'true', user_id: 'system-test' }
  assert.equal((await dispatch(200)).status, 'completed')
  assert.equal(forwarded, 3)
  assert.equal(db.prepare("SELECT count(*) n FROM system_test_requests WHERE purpose='fingerprint'").get().n, 7)
  assert.equal(balances().debits, previous.debits + 1)
  // Exercise the admin cleanup worker against this private database only.
  const when = db.prepare('SELECT min(measured_us) first, max(measured_us) last FROM system_test_requests WHERE account_id=?').get(account.id)
  const day = us => new Date(Math.floor(us / 1000)).toISOString().slice(0, 10)
  const protectedWallet = balances()
  const job = await api(prefix + 'usage/cleanup-tasks', {
    start_date: day(when.first), end_date: day(when.last), timezone: 'UTC', account_id: account.id, request_type: 'test',
  })
  let removed
  for (let i = 0; i < 100; i++) {
    removed = db.prepare('SELECT status,deleted_rows FROM usage_cleanup_tasks WHERE id=?').get(job.id)
    if (removed.status === 'succeeded' || removed.status === 'failed') break
    await wait(500)
  }
  assert.equal(removed.status, 'succeeded')
  assert.equal(removed.deleted_rows, 7)
  assert.equal(db.prepare('SELECT count(*) n FROM system_test_requests WHERE account_id=?').get(account.id).n, 0)
  assert.equal((await api(prefix + 'usage?scope=all&exact_total=true&account_id=' + account.id)).total, 3)
  assert.deepEqual(balances(), protectedWallet)
  console.log('OK: cleanup removed exactly seven diagnostic rows and kept three ordinary requests')
  db.close()
  mock.close()
  console.log('OK: mismatch, blocked traffic and tests, timeout renewal, inconclusive release, system receipts, unchanged personal billing and resumed traffic')
}

const stall = process.argv.includes('--stall')
const [image = 'easyapi-easyapi:latest', node = 'node:22-bookworm-slim'] = process.argv.slice(2).filter(arg => arg !== '--stall')
const volume = 'easyapi-fingerprint-test-' + randomUUID()
let app
try {
  docker(['volume', 'create', volume])
  app = docker(['run', '--rm', '-d', '--network', 'none', '-v', volume + ':/data',
    '--tmpfs', '/var/lib/easyapi-runtime:rw,exec,uid=10001,gid=10001,mode=0700',
    '-e', 'SECURITY_URL_ALLOWLIST_ALLOW_PRIVATE_HOSTS=true',
    '-e', 'SECURITY_URL_ALLOWLIST_ALLOW_INSECURE_HTTP=true',
    '-e', 'SECURITY_URL_ALLOWLIST_UPSTREAM_HOSTS=127.0.0.1',
    '-e', 'EASYAPI_OPENAI_ORIGIN=http://127.0.0.1:18887', image])
  const matched = cases.find(row => row.name === 'gpt')
  const samples = [...matched.outputs, null, ...cases.find(row => row.name === 'uniform').outputs]
  const script = '(' + exercise.toString() + ')(...' + JSON.stringify([samples, matched.expected.accepted_model, stall]) +
    ').then(()=>process.exit(0)).catch(e=>{console.log("FAILED",e.message); process.exit(0)})'
  const report = docker(['run', '--rm', '-i', '--network', 'container:' + app, '--user', '10001:10001',
    '-v', volume + ':/data', node, 'node', '--no-warnings', '-'], script)
  console.log(report)
  if (!report.includes('OK:')) process.exitCode = 1
} finally {
  try {
    if (app) docker(['stop', '--time', '3', app])
  } finally {
    docker(['volume', 'rm', volume])
  }
}
