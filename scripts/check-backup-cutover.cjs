// Disposable deployment with an in-memory S3 fixture on a private Docker network.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { setTimeout: pause } = require('node:timers/promises')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
const network = 'backup-check-' + randomUUID()
const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
const storage = `
const objects = new Map()
require('node:http').createServer(async (req, res) => {
  const key = req.url.split('?')[0]
  if (req.method === 'PUT') {
    const chunks = []
    for await (const bytes of req) chunks.push(bytes)
    const data = Buffer.concat(chunks)
    if (!key.endsWith('.sqlite.gz') || require('node:zlib').gunzipSync(data).subarray(0,15).toString() !== 'SQLite format 3') {
      res.writeHead(400).end()
      return
    }
    objects.set(key, data)
    res.end()
  } else if (req.method === 'GET' && objects.has(key)) {
    res.end(objects.get(key))
  } else res.writeHead(404).end()
}).listen(9000)`
async function until(read) {
  for (let i = 0; i < 180; i++) {
    if (await read()) return
    await pause(500)
  }
  throw Error('timeout')
}
async function run(image) {
  docker('network', 'create', '--internal', network)
  containers.push(docker('run', '-d', '--network', network, '--network-alias', 'storage', '--read-only', '--cap-drop=ALL', node, 'node', '-e', storage))
  const { id, base, auth, admin, login, call } = await site(containers, image)
  docker('network', 'connect', network, id)
  const root = 'admin/backups'
  await call(root + '/s3-config', 'PUT', {
    endpoint: 'http://storage:9000', bucket: 'fixture', access_key_id: randomUUID(),
    secret_access_key: randomUUID(), force_path_style: true
  })
  const backup = await request(base, '/api/v1/' + root, 'POST', auth.access_token, { expire_days: 0 }, 202)
  const path = `${root}/${backup.id}`
  await until(async () => {
    const row = await call(path, 'GET')
    if (row.status === 'failed') {
      const kind = ['could not create verified SQLite archive', 'S3 backup upload failed', 'S3 rejected backup upload'].indexOf(row.error_message)
      throw Error('backup failure ' + kind)
    }
    return row.status === 'completed' && row.size_bytes > 0
  })
  console.log('PASS SQLite gzip uploaded to isolated object storage')
  const group = await call('admin/groups', 'POST', { name: 'after-backup' })
  const restore = (password, status) => request(base, `/api/v1/${path}/restore`, 'POST', auth.access_token, { password }, status)
  await restore(randomUUID(), 400)
  assert.equal((await call(`admin/groups/${group.id}`, 'GET')).id, group.id)
  console.log('PASS rejected restore retains live data')
  await restore(admin.password, 202)
  await until(async () => {
    const r = await fetch(base + '/api/v1/' + path, { headers: { Authorization: 'Bearer ' + auth.access_token } }).catch(() => null)
    if (!r || r.status === 503) return false
    if (r.status === 401) return true
    assert.equal(r.status, 200)
    assert.notEqual((await r.json()).data.restore_status, 'failed')
    return false
  })
  const token = (await login()).access_token
  const restored = await request(base, '/api/v1/' + path, 'GET', token)
  assert.equal(restored.restore_status, 'completed')
  await request(base, `/api/v1/admin/groups/${group.id}`, 'GET', token, undefined, 404)
  assert.equal(docker('exec', id, 'find', '/data', '-name', '*.lease', '-o', '-name', '*.restore-*.sqlite'), '')
  console.log('PASS verified cutover invalidates sessions, removes new data and cleans staging files')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL isolated backup check', error.stack?.match(/check-backup-cutover.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : /^backup failure -?[0-9]+$/.test(error.message) ? error.message : error.name)
  process.exitCode = 1
}).finally(() => {
  for (const id of containers.reverse()) docker('rm', '-fv', id)
  docker('network', 'rm', network)
})
