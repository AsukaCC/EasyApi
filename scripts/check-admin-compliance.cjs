// Only called with synthetic administrators in isolated loopback rehearsals.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { chromium } = require('playwright');

async function acceptDialog(page) {
  const input = page.locator('#admin-compliance-phrase');
  const dialog = page.getByRole('dialog').filter({has: input});
  const submit = dialog.locator('.modal-footer button.btn-primary');
  await input.waitFor();
  await dialog.locator('.legal-document-content h1').waitFor();
  await page.keyboard.press('Escape');
  assert(await dialog.isVisible());
  await input.fill('fixture: wrong phrase');
  assert(await submit.isDisabled());
  const phrase = await dialog.locator('.components-admin-admin-compliance-dialog__panel-7').innerText();
  await input.fill(phrase.trim());
  const [res] = await Promise.all([page.waitForResponse(r => r.request().method() === 'POST' && new URL(r.url()).pathname === '/api/v1/admin/compliance/accept'), submit.click()]);
  assert.equal(res.status(),200);
  const data=(await res.json()).data;
  assert.equal(data.required,false);
  assert(data.acknowledgement.user_agent && data.acknowledgement.ip_address);
  await dialog.waitFor({state:'hidden'});
  return data.acknowledgement;
}
module.exports = acceptDialog;

async function check({base,token,user,width}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  assert([390,1280].includes(width));
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const page=await browser.newPage({viewport:{width,height:844},locale:width===390?'en-US':'zh-CN',serviceWorkers:'block'});
    page.setDefaultTimeout(10000);
    await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
    await page.goto(base+'/login');
    await page.evaluate(({token,user})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{token,user});
    const status=()=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/compliance');
    const [first]=await Promise.all([status(),page.goto(base+'/admin/users')]);
    assert.equal((await first.json()).data.required,true);
    const receipt=await acceptDialog(page);
    assert.equal(receipt.admin_user_id,user.id);
    const [fresh,users]=await Promise.all([status(),page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/users'),page.reload()]);
    assert.deepEqual((await fresh.json()).data.acknowledgement,receipt);
    assert.equal(users.status(),200);
    console.log(`PASS: ${width}px original compliance dialog, exact phrase and return to protected user list`);
  } finally { await browser.close(); }
}
if (require.main===module) check(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
