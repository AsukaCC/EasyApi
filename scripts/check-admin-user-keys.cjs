// Compare the original user menu with the connected admin key endpoint on isolated volumes.
const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {mkdir} = require('node:fs/promises')
const path = require('node:path')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function verify(browser, image, version, directory) {
  const containers = []
  try {
    const server = await site(containers, image)
    const user = {email:'subject@example.test',password:randomUUID()}
    const subject = await server.call('admin/users','POST',user)
    const jwt = await request(server.base,'/api/v1/auth/login','POST',null,user)
    await request(server.base,'/api/v1/keys','POST',jwt.access_token,{name:'Subject project'})
    await server.call('keys','POST',{name:'Operator project'})
    const endpoint = '/api/v1/admin/users/' + subject.id + '/api-keys'
    if (version === 'after') await request(server.base,endpoint,'GET',jwt.access_token,undefined,403)
    for (const width of [1280,390]) {
      const page = await open(browser,server.base,server.auth,width)
      try {
        await page.goto(server.base + '/admin/users')
        const row = page.locator('.data-table__row:visible, .data-table__mobile-card:visible').filter({hasText:user.email})
        const button = row.locator('.action-menu-trigger')
        await button.scrollIntoViewIfNeeded()
        await button.click()
        const action = page.locator('.action-menu-content').getByRole('button',{name:/API Keys/i})
        const [response] = await Promise.all([
          page.waitForResponse(r => new URL(r.url()).pathname === endpoint),
          action.click()
        ])
        const dialog = page.getByRole('dialog')
        await dialog.waitFor()
        if (version === 'after') {
          assert.equal(response.status(),200)
          await dialog.getByText('Subject project',{exact:true}).waitFor()
          assert.equal(await dialog.getByText('Operator project',{exact:true}).count(),0)
        } else {
          assert.equal(response.ok(),false)
        }
        await page.waitForFunction(() => {
          const overlay = document.querySelector('[role="dialog"]')
          const panel = overlay?.querySelector('.modal-content')
          return panel && getComputedStyle(overlay).opacity === '1' && getComputedStyle(panel).opacity === '1'
        })
        await page.screenshot({
          path:path.join(directory,version+'-'+width+'.png'),
          mask:[dialog.locator('.components-admin-user-user-api-keys-modal__description-4')],
          animations:'disabled'
        })
        await page.keyboard.press('Escape')
        await dialog.waitFor({state:'hidden'})
        console.log('PASS '+version+' '+width+'px original user menu, HTTP '+response.status()+', masked screenshot')
      } finally {await page.close()}
    }
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}

async function main() {
  const [previous,current,directory] = process.argv.slice(2)
  assert.ok(previous && current && directory,'Pass previous image, new image, and screenshot directory')
  await mkdir(directory,{recursive:true})
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    await verify(browser,previous,'before',directory)
    await verify(browser,current,'after',directory)
  } finally {await browser.close()}
}
main().catch(error => {console.error(error.message);process.exitCode=1})
