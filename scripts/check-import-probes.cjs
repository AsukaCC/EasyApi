// Exercise import-triggered measurements without forwarding any requests outside the container.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { docker, address, request, site, start, open } = require('./local-proxy-site.cjs')

const prefix = '/api/v1/admin/'
const proxy = (name, port) => ({ name, port, protocol: 'http', host: '127.0.0.1' })
const bundle = (proxies, accounts = []) => ({ proxies, accounts })
const account = (name, key) => ({ name, proxy_key: key, platform: 'openai', type: 'apikey', credentials: { api_key: randomUUID() } })
const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
const fixture = `
const http = require('node:http')
const seen = []
const pending = new Set()
let held = 0
for (let port = 18201; port <= 18212; port++) {
  http.createServer((req, res) => {
    const geo = req.url === 'http://ip-api.com/json/?lang=zh-CN'
    if (!geo && req.url !== 'http://api64.ipify.org/?format=json') return res.writeHead(400).end()
    if (geo) seen.push(port)
    const finish = () => {
      if (port === 18201) return res.writeHead(407).end()
      res.end(JSON.stringify(geo ? {status:'success',query:'192.0.2.80'} : {ip:'192.0.2.80'}))
    }
    if (geo && port === held) {
      pending.add(finish)
      res.on('close', () => pending.delete(finish))
    } else finish()
  }).listen(port, '127.0.0.1')
}
http.createServer((req,res) => {
  if (req.url.startsWith('/hold/')) held = Number(req.url.slice(6))
  if (req.url === '/release') {
    held = 0
    for (const finish of pending) finish()
    pending.clear()
  }
  res.end(JSON.stringify({seen, pending:pending.size}))
}).listen(18213,'127.0.0.1')`

function control(mock, path = '/') {
  return JSON.parse(docker('exec', mock, 'node', '-e',
    'fetch("http://127.0.0.1:18213"+process.argv[1]).then(r=>r.text()).then(console.log)', path))
}

async function until(read, matches) {
  const deadline = Date.now() + 8000
  do {
    const value = await read()
    if (matches(value)) return value
    await wait(50)
  } while (Date.now() < deadline)
  throw Error('Timed out waiting for ' + matches.toString())
}

async function upload(page, base, kind, file) {
  const proxies = kind === 'proxies'
  const target = prefix + kind + '/data'
  const form = proxies ? 'import-proxy-data-form' : 'import-data-form'
  await page.goto(base + '/admin/' + kind)
  if (proxies) {
    await page.getByRole('button', { name: /^Import$/i }).click()
  } else {
    await page.locator('.views-admin-accounts-view__action[aria-expanded]').click()
    await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-4)').click()
  }
  await page.locator('#' + form + ' input[type=file]').setInputFiles({
    name: 'synthetic.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(file))
  })
  const [response] = await Promise.all([
    page.waitForResponse(r => new URL(r.url()).pathname === target && r.request().method() === 'POST'),
    page.locator('button[form=' + form + ']').click()
  ])
  assert.equal(response.status(), 200)
  return { report: (await response.json()).data, body: response.request().postDataJSON(), form: page.locator('#' + form) }
}

async function main() {
  const [, , image, previous] = process.argv
  assert.ok(image && previous)
  const containers = []
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    const origin = await site(containers, previous)
    const a = proxy('A', 18201), b = proxy('B', 18202)
    assert.equal((await origin.call('admin/proxies/data','POST',{ data: bundle([a,b]) })).proxy_created, 2)
    const before = (await origin.call('admin/proxies','GET')).items
    const ids = Object.fromEntries(before.map(r => [r.name, r.id]))
    const member = { email: 'member@example.test', password: randomUUID() }
    await origin.call('admin/users', 'POST', member)
    docker('exec', origin.id, 'easyapi', 'backup', '/data/before.sqlite')
    docker('stop', origin.id)
    const volume = ['--volumes-from', origin.id]
    const next = start(containers, image, [...volume, '--add-host','ip-api.com:192.0.2.1','--add-host','api64.ipify.org:192.0.2.2'])
    let base = await address(next)
    const mock = docker('run','-d','--network','container:' + next,'--read-only','--cap-drop=ALL','node:22-bookworm-slim','node','-e',fixture)
    containers.push(mock)
    const token = origin.auth.access_token
    const ordinary = await request(base,'/api/v1/auth/login','POST',null,member)
    const call = (kind, data, status = 200) => request(base, prefix + kind + '/data', 'POST', token, data, status)
    const rows = async () => (await request(base,prefix+'proxies','GET',token)).items
    const sql = stmt => docker('run','--rm','--network','none',...volume,'--read-only','--cap-drop=ALL','--user','10001:10001',
      'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite'); db.exec(process.argv[1])",stmt)
    let nextPort = 18203
    for (const width of [1280,390]) {
      const page = await open(browser,base,origin.auth,width)
      const denied = await open(browser,base,ordinary,width)
      for (const kind of ['proxies','accounts']) {
        await denied.goto(base + '/admin/' + kind)
        await denied.waitForURL(u => !u.pathname.startsWith('/admin'))
        await request(base,prefix+kind+'/data','POST',ordinary.access_token,{data:bundle([b])},403)
      }
      await denied.close()
      const c = proxy('C' + width, nextPort++)
      const offset = control(mock,'/hold/' + b.port).seen.length
      const first = await upload(page,base,'proxies',bundle([b,a,b,c,proxy('invalid',0)]))
      assert.deepEqual([first.report.proxy_created,first.report.proxy_reused,first.report.proxy_failed],[1,3,1])
      await first.form.getByText(/#5.*port/).waitFor()
      const blocked = await until(() => control(mock), s => s.pending === 1 && s.seen.includes(c.port))
      assert.deepEqual(blocked.seen.slice(offset).sort(), [b.port,c.port].sort())
      control(mock,'/release')
      const processed = await until(() => control(mock), s => s.seen.length >= offset + 4)
      assert.deepEqual(processed.seen.slice(offset).filter(p => p !== c.port), [b.port,a.port,b.port])
      await until(rows, rs => rs.find(r => r.name === 'A')?.latency_status === 'failed' &&
        rs.find(r => r.name === c.name)?.latency_status === 'success')
      const d = {...proxy('D' + width, nextPort++), proxy_key:randomUUID()}
      const act = account('Bound' + width,d.proxy_key)
      control(mock,'/hold/' + d.port)
      const imported = await upload(page,base,'accounts',bundle([a,d,d],[act,{...act,proxy_key:'missing'}]))
      const r = imported.report
      assert.deepEqual([r.proxy_created,r.proxy_reused,r.account_created,r.account_failed],[1,2,1,1])
      await imported.form.getByText(/#2.*proxy_key/).waitFor()
      await until(() => control(mock), s => s.pending === 1)
      assert.deepEqual(await call('accounts',imported.body),r)
      assert.deepEqual(control(mock,'/release').seen.slice(offset+4),[d.port])
      const saved = await until(rows, rs => rs.find(p => p.name === d.name)?.latency_status === 'success')
      const linked = saved.find(p => p.name === d.name)
      assert.equal(linked.account_count,1)
      const [bound] = await request(base,prefix+'proxies/'+linked.id+'/accounts','GET',token)
      assert.equal(bound.name,act.name)
      await page.close()
    }
    // A real failed transaction must leave neither rows nor network work, including queued reuse.
    for (const [kind, table] of [['proxies','upstream_proxy_refs'],['accounts','account_import_receipts']]) {
      const newRow = {...proxy('Retry ' + kind,nextPort++),proxy_key:randomUUID()}
      const file = {data:bundle([b,newRow],kind==='accounts' ? [account('Retry bound',newRow.proxy_key)] : [])}
      const seen = control(mock).seen
      const when = kind === 'proxies'
        ? " WHEN (SELECT name FROM upstream_proxies WHERE id=NEW.proxy_id)='Retry proxies'" : ''
      if (kind === 'proxies') {
        sql("CREATE TRIGGER reject_import BEFORE INSERT ON "+table+when+" BEGIN SELECT RAISE(ABORT,'synthetic'); END")
      } else {
        // All row statements succeed, including the receipt; only COMMIT discovers the missing parent.
        sql("CREATE TABLE fixture_parent(id INTEGER PRIMARY KEY); " +
          "CREATE TABLE fixture_child(id INTEGER REFERENCES fixture_parent DEFERRABLE INITIALLY DEFERRED); " +
          "CREATE TRIGGER reject_import AFTER INSERT ON "+table+" BEGIN INSERT INTO fixture_child VALUES(1); END")
      }
      try {
        await call(kind,file,503)
        assert.ok(!(await rows()).some(r => r.name===newRow.name))
        if (kind === 'accounts') {
          const saved = await request(base,prefix+'accounts?search=Retry%20bound','GET',token)
          assert.equal(saved.total,0)
        }
        assert.deepEqual(control(mock).seen,seen)
      } finally {
        sql('DROP TRIGGER reject_import' + (kind === 'accounts' ? '; DROP TABLE fixture_child; DROP TABLE fixture_parent' : ''))
      }
      const retry = await call(kind,file)
      assert.deepEqual([retry.proxy_reused,retry.proxy_created],[1,1])
      assert.equal(retry.account_created, Number(kind==='accounts'))
      await until(rows,rs => rs.find(p=>p.name===newRow.name)?.latency_status==='success')
      const want = kind === 'accounts' ? [newRow.port] : [b.port,newRow.port]
      const after = await until(() => control(mock),s => s.seen.length >= seen.length + want.length)
      assert.deepEqual(after.seen.slice(seen.length).sort(),want.sort())
    }
    // A queued UUID resolves its current address after the preceding retest completes.
    const queue = [b,a,b]
    const offset = control(mock,'/hold/' + b.port).seen.length
    assert.equal((await call('proxies',{data:bundle(queue)})).proxy_reused,3)
    await until(() => control(mock),s => s.pending === 1)
    await request(base,prefix+'proxies/'+ids.A,'PUT',token,{port:18211})
    control(mock,'/release')
    const complete = await until(() => control(mock),s => s.seen.length >= offset+3)
    assert.deepEqual(complete.seen.slice(offset),[b.port,18211,b.port])
    await until(rows,rs => rs.find(p=>p.id===ids.A)?.latency_status==='success')
    const interrupted = proxy('Interrupted',18212)
    const pendingFile = {data:bundle([interrupted])}
    control(mock,'/hold/18212')
    const receipt = await call('accounts',pendingFile)
    assert.equal(receipt.proxy_created,1)
    await until(() => control(mock),s => s.pending===1)
    const settled = await rows()
    assert.ok(!Object.hasOwn(settled.find(r=>r.name===interrupted.name),'latency_status'))
    docker('kill','--signal=KILL',next)
    docker('start',next)
    base = await address(next)
    assert.deepEqual(await call('accounts',pendingFile),receipt)
    assert.deepEqual(await rows(),settled)
    docker('exec',next,'easyapi','backup','/data/after.sqlite')
    docker('stop',next)
    for (const [snap,dest,tag,expected] of [['before','old',previous,before],['after','new',image,settled],['after','rollback',previous,settled]]) {
      const key = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
      docker('run','--rm','--network','none',...volume,'-e',key,tag,'restore','/data/'+snap+'.sqlite','/data/'+dest)
      const id = start(containers,tag,[...volume,'-e',key,'-e','EASYAPI_DATA_DIR=/data/'+dest])
      const url = await address(id)
      const login = await request(url,'/api/v1/auth/login','POST',null,origin.admin)
      assert.deepEqual((await request(url,prefix+'proxies','GET',login.access_token)).items,expected)
      if (snap==='after') {
        assert.deepEqual(await request(url,prefix+'accounts/data','POST',login.access_token,pendingFile),receipt)
        assert.equal((await request(url,prefix+'accounts','GET',login.access_token)).total,3)
      }
      docker('stop',id)
    }
    console.log('PASS original 1280/390px file imports, roles, partial errors, async ordered retests, account binding and receipt replay, two rollback/retry paths, edited queued endpoint, interrupted work and three snapshot restores')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(err => { console.error(err); process.exitCode = 1 })
