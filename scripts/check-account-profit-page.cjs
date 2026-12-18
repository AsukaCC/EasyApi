const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {address,docker,open,site,start} = require('./local-proxy-site.cjs')

async function run() {
  const [previous,candidate] = process.argv.slice(2)
  assert.ok(previous && candidate, 'provide 0091 and candidate image tags')
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  const volume = docker('volume','create','easyapi-profit-page-'+randomUUID())
  const mount = ['--volume',volume+':/data']
  try {
    const old = await site(containers,previous,mount)
    await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts:[{
      name:'Profit sample',platform:'openai',type:'oauth',credentials:{access_token:randomUUID(),plan_type:'Team'},
      extra:{passive_weekly_quota:{used_percent:38,reset_at:4102444800}}
    }]}})
    const [account] = (await old.call('admin/accounts','GET')).items
    const list = '/api/v1/admin/accounts/profit'
    const detail = '/api/v1/admin/accounts/'+account.id+'/profit'
    docker('stop',old.id)
    docker('run','--rm','--network','none','--user','10001:10001',...mount,'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "const db=new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite');db.prepare(\"INSERT INTO account_profit_daily_rollups SELECT id,date('now','+8 hours'),name,1,7,'130000000000','40000000000','90000000000' FROM upstream_accounts\").run()")
    const server = start(containers,candidate,mount)
    const base = await address(server)
    for (const [width,cost] of [[1280,8.5],[390,15.5]]) {
      const page = await open(browser,base,old.auth,width)
      const response = path => page.waitForResponse(r=>new URL(r.url()).pathname===path && r.status()===200)
      const [initial] = await Promise.all([response(list),page.goto(base+'/admin/accounts/profit')])
      const [item] = (await initial.json()).data.items
      assert.equal(item.quota_7d.used_percent,38)
      assert.equal(item.period_7d.profit_points,9)
      const row = page.locator('tr').filter({hasText:'Profit sample'}).last()
      await page.locator('.account-profit-view__table-wrap').evaluate(el=>{el.scrollLeft=el.scrollWidth})
      if (width===390 && process.env.PROFIT_PAGE_SCREENSHOT) {
        await page.screenshot({path:process.env.PROFIT_PAGE_SCREENSHOT})
      }
      await row.locator('.account-profit-view__icon-action').click()
      await page.locator('#account-profit-cost-form input').fill(String(cost))
      const [,updated] = await Promise.all([response(detail+'-settings'),response(list),
        page.locator('button[form="account-profit-cost-form"]').click()])
      assert.equal((await updated.json()).data.items[0].period_30d.profit_points,13-cost)
      const [loaded] = await Promise.all([response(detail),row.locator('.account-profit-view__detail').click()])
      const report = (await loaded.json()).data
      assert.equal(report.period_30d.profit_points,13-cost)
      assert.equal(report.lifetime.profit_points,9)
      const summary = page.locator('.account-profit-modal__subscription-cost').first()
      await summary.waitFor()
      assert.ok((await summary.textContent()).includes(String(cost)))
      await page.close()
      console.log('Passed account profit page at '+width+'px')
    }
    console.log('Passed 0091 upgrade and desktop/mobile account profit list, cost edit, refresh and detail')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    docker('volume','rm',volume)
  }
}
run().catch(err=>{console.error(err.message);process.exitCode=1})
