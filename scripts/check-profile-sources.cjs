const assert = require('node:assert/strict')
const {execFileSync} = require('node:child_process')
const {createHash, randomUUID} = require('node:crypto')
const {mkdtemp, rm} = require('node:fs/promises')
const {tmpdir} = require('node:os')
const path = require('node:path')
const {chromium} = require('playwright')
const {site, open, docker, address, request} = require('./local-proxy-site.cjs')

async function main() {
  const directory = await mkdtemp(path.join(tmpdir(), 'easyapi-profile-source-'))
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2], ['--volume', directory + ':/data'])
    const member = {email:'member@example.test', password:randomUUID()}
    await server.call('admin/users', 'POST', member)
    docker('stop', server.id)
    const digest = createHash('sha256').update('Original').digest('hex')
    execFileSync('sqlite3', [path.join(directory, 'easyapi.sqlite'), `BEGIN;
      UPDATE users SET username='Original';
      INSERT INTO profile_identity_sources
        SELECT id, id, 'wechat', 'wechat-main', 1, X'${digest}', zeroblob(32) FROM users;
      COMMIT;`])
    docker('start', server.id)
    const base = await address(server.id)
    for (const [account, width] of [[server.admin,1280],[member,390]]) {
      const auth = await request(base, '/api/v1/auth/login', 'POST', null, account)
      const page = await open(browser, base, auth, width)
      try {
        await page.goto(base + '/profile')
        const hint = page.getByText('Nickname is currently synced from WeChat', {exact:true})
        await hint.first().waitFor()
        const field = page.locator('#username')
        await field.fill('Updated')
        const [reply] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/user' && r.request().method() === 'PUT'),
          page.locator('form').filter({has:field}).locator('button[type="submit"]').click(),
        ])
        assert.equal(reply.status(), 200)
        assert.equal((await reply.json()).data.username, 'Updated')
        await hint.first().waitFor({state:'detached'})
        await page.reload()
        await field.waitFor()
        assert.equal(await field.inputValue(), 'Updated')
        assert.equal(await hint.count(), 0)
        console.log('PASS',width,'nickname source, edit, refresh')
      } finally { await page.close() }
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
    await rm(directory,{recursive:true,force:true})
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
