const assert = require('node:assert/strict')
const {execFileSync} = require('node:child_process')
const {randomUUID} = require('node:crypto')
const {mkdtemp, rm} = require('node:fs/promises')
const {tmpdir} = require('node:os')
const path = require('node:path')
const {chromium} = require('playwright')
const {site, open, docker, address, request} = require('./local-proxy-site.cjs')

async function verify(browser, base, account, width, email, verified) {
  const auth = await request(base, '/api/v1/auth/login', 'POST', null, account)
  const page = await open(browser, base, auth, width)
  const card = page.locator('.card').filter({has:page.locator('.components-user-profile-profile-balance-notify-card__heading')}).last()
  const row = card.locator('.components-user-profile-profile-balance-notify-card__panel-7').filter({hasText:email})
  const response = (method, endpoint) => page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === '/api/v1/user/' + endpoint)
  try {
    await page.goto(base + '/profile')
    await row.waitFor()
    await card.screenshot({path:path.join(__dirname,'../docs/evidence', 'notify-email-' + width + '-before.png')})
    for (const disabled of [true,false]) {
      const [reply] = await Promise.all([response('PUT','notify-email/toggle'), row.locator('label').click()])
      assert.equal(reply.status(),200)
      assert.deepEqual((await reply.json()).data.balance_notify_extra_emails,[{email,disabled,verified}])
      await page.reload()
      await row.waitFor()
      assert.equal(await row.locator('input[type="checkbox"]').isChecked(), !disabled)
    }
    const [removed, read] = await Promise.all([response('DELETE','notify-email'),response('GET','profile'),row.getByRole('button',{name:/remove/i}).click()])
    assert.equal(removed.status(),200)
    assert.equal(read.status(),200)
    assert.equal((await read.json()).data.balance_notify_extra_emails,null)
    await row.waitFor({state:'detached'})
    await card.screenshot({path:path.join(__dirname,'../docs/evidence', 'notify-email-' + width + '-after.png')})
    await page.reload()
    await card.waitFor()
    assert.equal(await row.count(),0)
    console.log('PASS', width, 'toggle, reload, remove last email and reload')
  } finally { await page.close() }
}

async function main() {
  const folder = await mkdtemp(path.join(tmpdir(),'easyapi-notify-'))
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,process.argv[2],['--volume',folder+':/data'])
    const member = {email:'member@example.test',password:randomUUID()}
    await server.call('admin/users','POST',member)
    await server.call('admin/settings','PUT',{balance_low_notify_enabled:true})
    docker('stop',server.id)
    execFileSync('sqlite3',[path.join(folder,'easyapi.sqlite'),`UPDATE user_directory_profiles SET notice_emails=CASE WHEN user_id IN (SELECT id FROM users WHERE role='admin') THEN '[{"email":"new@example.test","verified":true,"disabled":false}]' ELSE '["old@example.test"]' END`])
    docker('start',server.id)
    const base = await address(server.id)
    await verify(browser,base,member,390,'old@example.test',false)
    await verify(browser,base,server.admin,1280,'new@example.test',true)
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    await rm(folder,{recursive:true,force:true})
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
