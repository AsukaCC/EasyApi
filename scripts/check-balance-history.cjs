// Use a loopback candidate and synthetic owner. Never print a session or a row.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {chromium} = require('playwright');
const {base, user, token, owner, count} = JSON.parse(fs.readFileSync(0, 'utf8'));
const oldDist = process.env.EASYAPI_WALLET_BASELINE_DIST;
const evidence = path.join(__dirname, '../docs/evidence/wallet-history');

async function verify(browser, width, before) {
  const p = await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
  p.setDefaultTimeout(8000);
  try {
    let fail = before;
    const endpoint = `/api/v1/admin/users/${owner}/balance-history`;
    await p.route('**/*', async r => {
      const u = new URL(r.request().url());
      if (u.origin !== base) return r.abort();
      if (fail && u.pathname === endpoint) return r.fulfill({status:503,json:{code:503,reason:'WALLET_HISTORY_UNAVAILABLE',message:'Wallet history has not been reconciled'}});
      if (before && r.request().isNavigationRequest()) return r.fulfill({path:path.join(oldDist,'index.html')});
      if (before && u.pathname.startsWith('/assets/')) {
        const file=path.resolve(oldDist,'.'+u.pathname);
        assert(file.startsWith(path.resolve(oldDist,'assets')+path.sep));
        return r.fulfill({path:file});
      }
      return r.continue();
    });
    await p.goto(base+'/login');
    await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    const wait = tail => p.waitForResponse(r => new URL(r.url()).pathname===tail);
    const records=p.waitForResponse(r=>{const u=new URL(r.url());return u.pathname==='/api/v1/admin/usage'&&u.searchParams.get('user_id')===owner;});
    const [list]=await Promise.all([records,p.goto(base+'/admin/usage?user_id='+owner)]);
    const person=(await list.json()).data.items.find(row=>row.user_id===owner)?.user;assert(person?.email);
    const open=p.locator('.components-admin-usage-usage-table__action-2:visible').filter({hasText:person.email}).first();
    const dialog=p.getByRole('dialog');
    const entries=dialog.locator('.components-admin-user-user-balance-history-modal__panel-12');
    const load=async action=>{const [response]=await Promise.all([wait(endpoint),action()]);return response;};
    if (!before) {
      const r=await load(()=>open.click());assert.equal(r.status(),200);
      const first=(await r.json()).data;assert.equal(first.total,count);
      await entries.first().waitFor();assert.equal(await entries.count(),15);
      assert.equal(first.items[0].type,'capture');assert.equal(first.items[0].value,0);
      await dialog.getByText('wallet-row-1',{exact:true}).waitFor();
      const next=dialog.locator('.components-admin-user-user-balance-history-modal__panel-16 button').last();
      const second=(await (await load(()=>next.click())).json()).data;
      assert.equal(second.page,2);assert.equal(second.total_recharged,first.total_recharged);
      await dialog.getByText('wallet-row-16',{exact:true}).waitFor();
      assert.equal(await entries.count(),2);assert(await next.isDisabled());
      await p.keyboard.press('Escape');await dialog.waitFor({state:'hidden'});
      fail=true;
    }
    const failure=await load(()=>open.click());assert.equal(failure.status(),503);
    const error=before?dialog.locator('.components-admin-user-user-balance-history-modal__description-7'):dialog.getByRole('alert');
    await error.waitFor();assert.equal(await entries.count(),0);
    if (!before) assert.equal(await dialog.locator('.components-admin-user-user-balance-history-modal__text-4').innerText(),'—');
    await dialog.screenshot({path:path.join(evidence,`${before?'before':'after'}-${width}.png`),animations:'disabled'});
    console.log(`PASS: ${before?'baseline failure state':'wallet history pagination and unavailable state'} at ${width}px`);
  } finally {await p.close();}
}
(async()=>{
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);assert.equal(count,17);
  fs.mkdirSync(evidence,{recursive:true});
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {for (const width of [1280,390]) {if (oldDist) await verify(browser,width,true);await verify(browser,width,false);}}
  finally {await browser.close();}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
