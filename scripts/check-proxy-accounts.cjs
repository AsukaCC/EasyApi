const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base,user,token,proxyId}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,390]) {
      const page = await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
      await page.route('**/*',r => new URL(r.request().url()).origin===base?r.continue():r.abort());
      await page.goto(base+'/login');
      await page.evaluate(({user,token})=>{
        localStorage.setItem('auth_user',JSON.stringify(user));
        localStorage.setItem('auth_token',token);
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
      },{user,token});
      const list='/api/v1/admin/proxies';
      const wait=path=>page.waitForResponse(r=>new URL(r.url()).pathname===path);
      const [response, choices]=await Promise.all([wait(list),wait(list+'/all'),page.goto(base+'/admin/proxies')]);
      assert.equal(response.status(),200);
      assert.equal(new URL(choices.url()).searchParams.get('with_count'),'true');
      const counted=(await choices.json()).data;
      assert.equal(counted.length,1);
      assert.equal(counted[0].account_count,2);
      let writes=0;
      page.on('request',r=>{if(r.url().startsWith(base+list)&&r.method()!=='GET')writes++;});
      const count=page.locator('.views-admin-proxies-view__action-4');
      const [accounts]=await Promise.all([wait(list+'/'+proxyId+'/accounts'),count.click()]);
      assert.equal(accounts.status(),200);
      const dialog=page.getByRole('dialog');
      for (const [name,note] of [['Linked first','visible note'],['Linked second','-']]) {
        const row=dialog.getByRole('row').filter({hasText:name});
        await row.getByText(note,{exact:true}).waitFor();
      }
      assert.equal(await dialog.getByText('Not linked',{exact:true}).count(),0);
      await dialog.getByRole('button',{name:/^(close|关闭)$/i}).last().click();
      await dialog.waitFor({state:'hidden'});
      await page.getByRole('button',{name:'Create Proxy',exact:true}).first().click();
      const menu=page.locator('.select-dropdown-portal:visible');
      await dialog.locator('label').filter({hasText:'Expiry fallback'}).locator('..').locator('.select-trigger').click();
      await menu.getByText('Backup proxy',{exact:true}).click();
      const backup=dialog.locator('label').filter({hasText:'Backup proxy'}).locator('..').locator('.select-trigger');
      await backup.click();
      await menu.getByText('Linked proxy (proxy.invalid:80)',{exact:true}).click();
      assert.match(await backup.innerText(),/Linked proxy/);
      await dialog.getByRole('button',{name:'Cancel',exact:true}).click();
      const [plain]=await Promise.all([wait(list+'/all'),page.goto(base+'/admin/accounts')]);
      assert.equal(new URL(plain.url()).searchParams.has('with_count'),false);
      const items=(await plain.json()).data;
      assert.equal(items.length,1);
      assert.equal(items[0].id,proxyId);
      assert.equal(Object.hasOwn(items[0],'account_count'),false);
      page.on('request',r=>{if(new URL(r.url()).pathname==='/api/v1/admin/accounts' && r.method()!=='GET')writes++;});
      await page.getByRole('button',{name:'Create Account',exact:true}).first().click();
      const selector=dialog.locator('.components-common-proxy-selector__panel .select-trigger');
      await selector.click();
      await menu.getByText('Linked proxy',{exact:true}).click();
      assert.match(await selector.innerText(),/Linked proxy/);
      await dialog.locator('.base-dialog__close').click();
      await dialog.waitFor({state:'hidden'});
      assert.equal(writes,0);
      await page.close();
    }
  } finally { await browser.close(); }
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(err=>{console.error(err.message);process.exitCode=1;});
