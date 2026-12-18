const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { chromium } = require('playwright')
const { address, docker, open, request, site } = require('./local-proxy-site.cjs')

const root = '/api/v1/admin/accounts'
const size = 1001
const tier = 'team_plus'

async function run() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2])
    const names = Array.from({length:size}, (_, i) => 'Member ' + i)
    const accounts = [...names, 'Comparison'].map((name, i) => ({
      name, platform:'openai', type:'oauth', priority:3,
      credentials:{access_token:randomUUID(), plan_type:i === size ? 'pro' : 'Team / Plus'}
    }))
    const imported = await server.call('admin/accounts/data','POST',{data:{accounts,proxies:[]}})
    assert.equal(imported.account_created, size + 1)
    const known = new Map()
    for (const page of [1, 2]) {
      const result = await server.call('admin/accounts?page_size=1000&page=' + page,'GET')
      for (const row of result.items) known.set(row.name, row.id)
    }
    const ids = names.map(name => known.get(name)).sort()
    assert.equal(new Set(ids).size, size)
    assert.equal(known.size, size + 1)
    for (const width of [1280,390]) {
      const page = await open(browser, server.base, server.auth, width)
      await page.goto(server.base + '/admin/accounts')
      await page.locator('.components-admin-account-account-table-filters__field').nth(1).click()
      await page.getByRole('option',{name:'Team Plus (1001)',exact:true}).click()
      const selectAll = page.getByRole('button',{name:'Select all results (1001)',exact:true})
      await selectAll.waitFor()
      const response = path => page.waitForResponse(r => new URL(r.url()).pathname === root + path)
      if (width === 1280) {
        await selectAll.click()
        await page.getByText('All 1001 account(s) selected',{exact:true}).waitFor()
        const [reply] = await Promise.all([response('/bulk-update'),
          page.getByRole('button',{name:'Disable Scheduling',exact:true}).click()])
        assert.equal(reply.status(),200)
        assert.deepEqual(reply.request().postDataJSON().account_ids.sort(),ids)
        assert.deepEqual((await reply.json()).data.success_ids.sort(),ids)
      } else {
        await page.getByRole('button',{name:'Update Accounts',exact:true}).click()
        const dialog = page.getByRole('dialog')
        await dialog.locator('#bulk-edit-priority-enabled').check()
        await dialog.locator('#bulk-edit-priority').fill('19')
        const [reply] = await Promise.all([response('/bulk-update'),
          dialog.getByRole('button',{name:'Update Accounts',exact:true}).click()])
        assert.equal(reply.status(),200)
        const body = reply.request().postDataJSON()
        assert.equal(body.filters.subscription_tier,tier)
        assert.ok(!body.account_ids?.length)
        assert.deepEqual((await reply.json()).data.success_ids.sort(),ids)
        await dialog.waitFor({state:'hidden'})
        await page.locator('.views-admin-accounts-view__action[aria-expanded]').click()
        await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-5)').click()
        const [exported,download] = await Promise.all([response('/data'),page.waitForEvent('download'),
          page.locator('.confirm-dialog__button--confirm').click()])
        const query = new URL(exported.url()).searchParams
        assert.equal(query.get('subscription_tier'),tier)
        assert.equal(query.has('ids'),false)
        const chunks = []
        try {
          for await (const chunk of await download.createReadStream()) chunks.push(chunk)
          const pack = JSON.parse(Buffer.concat(chunks))
          assert.deepEqual(pack.accounts.map(a => a.name).sort(),names.toSorted())
          assert.ok(pack.accounts.every(a => a.priority === 19))
        } finally {await download.delete()}
      }
      await page.close()
    }
    docker('restart',server.id)
    const base = await address(server.id)
    const read = path => request(base,root + path,'GET',server.auth.access_token)
    const excluded = await read('/' + known.get('Comparison'))
    assert.equal(excluded.priority,3)
    assert.equal(excluded.schedulable,true)
    const saved = []
    for (const page of [1,2]) {
      const rows = await read('?subscription_tier=team_plus&page_size=1000&page=' + page)
      assert.ok(rows.items.every(a => a.priority === 19 && !a.schedulable))
      saved.push(...rows.items.map(a => a.id))
    }
    assert.deepEqual(saved.sort(),ids)
    console.log('PASS: tier-scoped selection, filtered edit, downloaded file, and restart preserved the 1001-account scope')
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
run().catch(err => {console.error(err.message); process.exitCode = 1})
