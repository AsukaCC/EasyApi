const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { randomUUID } = require('node:crypto')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { address, docker, open, request, site, start } = require('./local-proxy-site.cjs')

async function checkEditor(base, auth, name, expected) {
  const browser = await require('playwright').chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      await page.goto(base + '/admin/accounts/profit')
      const row = page.locator('tr').filter({ hasText: name }).last()
      await row.locator('.account-profit-view__icon-action').click()
      assert.equal(await page.locator('#account-profit-cost-form input').inputValue(), expected)
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

async function checkAllHistory(base, auth, name, account) {
  const browser = await require('playwright').chromium.launch({ executablePath: process.env.CHROME_BIN })
  try {
    for (const width of [1280, 390]) {
      const page = await open(browser, base, auth, width)
      await page.goto(base + '/admin/accounts/profit')
      await page.locator('tr').filter({ hasText: name }).last().locator('.account-profit-view__detail').click()
      const all = page.getByRole('button', { name: 'All history', exact: true })
      const loaded = page.waitForResponse(response => {
        const url = new URL(response.url())
        return url.pathname === '/api/v1/admin/accounts/' + account + '/profit' &&
          url.searchParams.get('from') === '2020-01-01'
      })
      await all.click()
      const response = await loaded
      assert.equal(response.status(), 200)
      assert.equal((await response.json()).data.lifetime.profit_points, -2)
      const profit = page.locator('.account-profit-modal__period.is-lifetime strong.is-profit')
      assert.equal(await profit.innerText(), '-2.00 points')
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

function database(id, script, ...args) {
  return docker('run', '--rm', '--network', 'none', '--user', '10001:10001',
    '--volumes-from', id, 'node:22-bookworm-slim', 'node', '--disable-warning=ExperimentalWarning',
    '-e', "const db=new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite');" + script, ...args)
}

async function run() {
  const [oldImage, newImage, scenario] = process.argv.slice(2)
  const withCost = scenario === '--profit-cost'
  const withHistory = scenario === '--profit-history'
  assert.ok(oldImage && newImage, 'provide 0093 and candidate image tags')
  const containers = []
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'account-origin-'))
  try {
    const source = await site(containers, oldImage)
    const oldTarget = await site(containers, oldImage)
    const sourceId = randomUUID()
    const row = { name: 'Synthetic', platform: 'openai', type: 'oauth', credentials: { access_token: randomUUID() } }
    const created = await source.call('admin/accounts/data', 'POST', { data: { accounts: [row], proxies: [] } })
    assert.equal(created.account_created, 1)
    const account = database(source.id, "console.log(db.prepare('SELECT id FROM upstream_accounts').get().id)")
    const zip = path.join(dir, 'accounts.zip')
    execFileSync('go', ['run', 'scripts/account-export/main.go', source.base, sourceId, zip], {
      input: account, env: { ...process.env, EASYAPI_EXPORT_SESSION: source.auth.access_token }
    })
    const checked = execFileSync('python3', ['scripts/import-account-backup.py', '--check-only', zip], {
      encoding: 'utf8', env: { ...process.env, EASYAPI_IMPORT_SESSION: '' }
    })
    assert.deepEqual(JSON.parse(checked), { source_id: sourceId, exported: 1, shadow: 0, unavailable: 0 })
    const version = id => database(id, "console.log(db.prepare('SELECT max(version) AS v FROM _sqlx_migrations').get().v)")
    assert.equal(version(oldTarget.id), '93')
    docker('stop', oldTarget.id)
    // Synthetic candidate metadata; the PostgreSQL snapshot import is exercised separately.
    database(oldTarget.id, "db.prepare('INSERT INTO legacy_account_profit_manifest VALUES(1,?,0,?)').run(process.argv[1],Number(process.argv[2]))", sourceId, withCost ? '1' : '0')
    if (withCost) {
      database(oldTarget.id, "db.prepare('INSERT INTO legacy_account_profit_settings VALUES(?,?,?,?)').run(process.argv[1],'12.2500000001',1000001,2000002)", account)
    }
    const target = start(containers, newImage, ['--volumes-from', oldTarget.id])
    let base = await address(target)
    const targetVersion = Number(version(target))
    assert.ok(targetVersion >= 94)
    const load = () => execFileSync('python3', ['scripts/import-account-backup.py', base, zip], {
      encoding: 'utf8', env: { ...process.env, EASYAPI_IMPORT_SESSION: oldTarget.auth.access_token }
    }).trim().split(' ')
    const [original, mapped] = load()
    assert.equal(original, account)
    assert.notEqual(mapped, account)
    const read = () => request(base, '/api/v1/admin/accounts/' + mapped, 'GET', oldTarget.auth.access_token)
    assert.equal((await read()).name, row.name)
    const checkHistory = async () => {
      const get = suffix => request(base, '/api/v1/admin/accounts/' + suffix, 'GET', oldTarget.auth.access_token)
      const report = await get(mapped + '/profit?from=2021-01-01&to=2021-01-02')
      assert.deepEqual(report.history.map(day => day.requests), [1, 2])
      const totals = { revenue_points: 4, cost_usd: 6, profit_points: -2, requests: 3, tokens: 13 }
      assert.deepEqual(report.lifetime, totals)
      const list = await get('profit')
      assert.deepEqual(list.items.find(item => item.id === mapped).lifetime, totals)
    }
    if (withHistory) {
      // Synthetic archive and original creation date for the runtime profit contract.
      database(target, `const [source, account] = process.argv.slice(1);
        db.exec("UPDATE installation SET native_dispatch=0");
        if (Number(process.argv[3]) >= 95) {
          db.prepare("INSERT INTO legacy_account_creation_manifest VALUES(1,?,1)").run(source);
          db.prepare("INSERT INTO legacy_account_creation_times VALUES(?,1577836800000000)").run(account);
        } else {
          db.exec("UPDATE upstream_account_data SET created_at='2020-01-01T00:00:00Z'");
        }
        db.prepare("UPDATE legacy_account_profit_manifest SET stored_days=2").run();
        db.prepare("INSERT INTO legacy_usage_manifest VALUES(1,?,1,1,1,'0','0','0')").run(source);
        db.prepare("INSERT INTO legacy_admin_usage_manifest VALUES(1,?,1)").run(source);
        db.prepare("INSERT INTO legacy_account_profit_days VALUES(?,'2021-01-01','previous',2,10,'1','2','-1',1,1,1),(?,'2021-01-02','previous',9,90,'99','99','0',1,1,1)").run(account,account);
        const amounts = {account_id:account,total_cost:4,actual_cost:3,input_tokens:1,output_tokens:2,cache_creation_tokens:0,cache_read_tokens:0};
        db.prepare("INSERT INTO legacy_usage_history(id,user_id,measured_us,raw_model,raw_kind,raw_stream,hide_old_test,doc,admin_doc) SELECT 'sample',id,1609588800000000,'m',1,0,0,?,? FROM users LIMIT 1")
          .run(JSON.stringify(amounts),JSON.stringify({account_stats_cost:4,account_rate_multiplier:1}));`, sourceId, account, String(targetVersion))
      await checkHistory()
    }
    const profit = route => request(base, '/api/v1/admin/accounts/' + route, 'GET', oldTarget.auth.access_token)
    const checkCost = async expected => {
      const list = await profit('profit')
      const entry = list.items.find(item => item.id === mapped)
      assert.ok(entry)
      assert.equal(entry.subscription_cost_points, expected)
      assert.equal(entry.period_30d.subscription_cost_points, expected)
      const detail = await profit(mapped + '/profit')
      assert.equal(detail.period_30d.subscription_cost_points, expected)
    }
    if (withCost) {
      await checkCost(12.2500000001)
      if (process.argv.includes('--browser')) await checkEditor(base, oldTarget.auth, row.name, '12.2500000001')
      const put = value => request(base, '/api/v1/admin/accounts/' + mapped + '/profit-settings', 'PUT',
        oldTarget.auth.access_token, { subscription_cost_points: value })
      await put(4.5)
      load()
      await checkCost(4.5)
      await put(null)
    }
    docker('stop', target)
    database(target, "db.exec('DELETE FROM account_import_receipts')")
    docker('start', target)
    base = await address(target)
    assert.deepEqual(load(), [original, mapped])
    if (withHistory) {
      await checkHistory()
      if (process.argv.includes('--browser')) await checkAllHistory(base, oldTarget.auth, row.name, mapped)
    }
    assert.equal((await read()).name, row.name)
    if (withCost) {
      await checkCost(undefined)
      if (process.argv.includes('--browser')) await checkEditor(base, oldTarget.auth, row.name, '')
    }
    assert.equal(database(target, "console.log(db.prepare('SELECT count(*) AS n FROM upstream_accounts').get().n)"), '1')
    console.log('Passed upgrade from 0093 to ' + targetVersion + ', source ZIP import, target lookup and durable replay after restart')
  } finally {
    for (const id of containers.reverse()) docker('rm', '-fv', id)
    fs.rmSync(dir, { recursive: true, force: true })
  }
}

run().catch(err => { console.error(err.message); process.exitCode = 1 })
