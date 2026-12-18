const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN})
  try {
    const server = await site(containers, process.argv[2])
    const credentials = {email:'reader@example.test', password:randomUUID()}
    await server.call('admin/users', 'POST', credentials)
    const member = await request(server.base, '/api/v1/auth/login', 'POST', null, credentials)
    for (const width of [1280, 390]) {
      const admin = await open(browser, server.base, server.auth, width)
      const heading = 'Published guide ' + width
      try {
        await admin.goto(server.base + '/admin/usage-guide/settings')
        const editor = admin.locator('.usage-guide-editor')
        const toggle = editor.getByRole('switch')
        await admin.waitForFunction(() => document.querySelector('.usage-guide-editor textarea')?.value.length > 0)
        await editor.locator('textarea').fill('# ' + heading + '\n\nOriginal editor.')
        await editor.getByRole('heading', {name:heading}).waitFor()
        if (!(await toggle.isChecked())) await toggle.click()
        const [saved] = await Promise.all([
          admin.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === '/api/v1/admin/settings'),
          editor.getByRole('button', {name:'Save', exact:true}).click(),
        ])
        assert.equal(saved.status(), 200)
        const reader = await open(browser, server.base, member, width)
        try {
          await reader.goto(server.base + '/usage-guide')
          await reader.locator('.usage-guide-content').getByRole('heading', {name:heading}).waitFor()
          assert.ok(await reader.locator('.usage-guide-header time').getAttribute('datetime'))
        } finally { await reader.close() }
      } finally { await admin.close() }
      console.log('PASS', width, 'original editor publish, separate user reads Markdown and timestamp')
    }
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1 })
