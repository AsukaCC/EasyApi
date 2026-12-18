const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {chromium} = require('playwright')
const {docker, open, request, site} = require('./local-proxy-site.cjs')

async function verify(browser, server, account, width) {
  const auth = await request(server.base, '/api/v1/auth/login', 'POST', null, account)
  const page = await open(browser, server.base, auth, width)
  const preview = page.getByTestId('profile-avatar-preview')
  const put = () => page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === '/api/v1/user')
  try {
    await page.goto(server.base + '/profile')
    for (const color of ['navy','green']) {
      const png = await page.evaluate(color => {
        const canvas = document.createElement('canvas')
        canvas.width = canvas.height = 32
        const ctx = canvas.getContext('2d')
        ctx.fillStyle = color
        ctx.fillRect(0,0,32,32)
        return canvas.toDataURL('image/png').split(',')[1]
      }, color)
      await page.getByTestId('profile-avatar-file-input').setInputFiles({name:'test.png',mimeType:'image/png',buffer:Buffer.from(png,'base64')})
      await page.waitForFunction(color => {
        const img = document.querySelector('[data-testid="profile-avatar-preview"]')
        if (!img?.naturalWidth) return false
        const ctx = document.createElement('canvas').getContext('2d')
        ctx.drawImage(img,0,0)
        const [,g,b] = ctx.getImageData(0,0,1,1).data
        return color === 'green' ? g > b : b > g
      },color)
      const [reply] = await Promise.all([put(),page.getByTestId('profile-avatar-save').click()])
      assert.equal(reply.status(),200)
      const url = (await reply.json()).data.avatar_url
      await page.reload()
      await page.waitForFunction(url => {
        const img = document.querySelector('[data-testid="profile-avatar-preview"]')
        return img?.src === url && img.naturalWidth > 0
      },url)
    }
    const [reply] = await Promise.all([put(),page.getByTestId('profile-avatar-delete').click()])
    assert.equal(reply.status(),200)
    assert.equal((await reply.json()).data.avatar_url, undefined)
    await preview.waitFor({state:'detached'})
    await page.reload()
    await page.getByTestId('profile-avatar-file-input').waitFor({state:'attached'})
    assert.equal(await preview.count(),0)
    console.log('PASS',width,'uploaded, replaced, refreshed and cleared avatar')
  } finally { await page.close() }
}

async function main() {
  const containers = []
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN})
  try {
    const server = await site(containers,process.argv[2])
    const member = {email:'member@example.test',password:randomUUID()}
    await server.call('admin/users','POST',member)
    await verify(browser,server,member,390)
    await verify(browser,server,server.admin,1280)
  } finally {
    await browser.close()
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(error => {console.error(error.message); process.exitCode = 1})
