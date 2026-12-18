// Original group editor on isolated, callback-free fixtures; never log tokens or account payloads.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base, user, token, target, left, right, accounts}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  const path = '/api/v1/admin/groups';
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
      try {
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        await page.goto(base + '/login');
        await page.evaluate(({token,user}) => {
          localStorage.setItem('auth_token',token);
          localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{token,user});
        const response = (p,method) => page.waitForResponse(r => new URL(r.url()).pathname===p && r.request().method()===method);
        const [res] = await Promise.all([response(path,'GET'),page.goto(base+'/admin/groups')]);
        const groups = (await res.json()).data.items;
        const group = id => groups.find(g=>g.id===id);
        const row = width===1280 ? page.locator(`tr[data-row-id="${target}"]`) : page.locator('.data-table__mobile-card').filter({has:page.getByText(group(target).name,{exact:true})});
        const form=page.locator('#edit-group-form');
        const open = () => row.locator('button.views-admin-groups-view__action-2').click();
        const selector=form.locator('.select-trigger').filter({hasText:'选择分组以复制其账号'});
        const selected=form.locator('.views-admin-groups-view__text-17');
        const sources=width===1280 ? [left,right] : [right];
        await open();
        for (const id of sources) {
          await selector.click();
          const options=page.getByRole('option');
          assert(!(await options.allTextContents()).some(t=>t.trim().startsWith(group(target).name+' - ')));
          await options.filter({hasText:group(id).name+' - '}).click();
        }
        assert.equal(await selected.count(),sources.length);
        const [write,reload]=await Promise.all([response(path+'/'+target,'PUT'),response(path,'GET'),page.locator('button[form="edit-group-form"]').click()]);
        assert.equal(write.status(),200);
        assert.deepEqual(write.request().postDataJSON().copy_accounts_from_group_ids,sources);
        assert.equal((await reload.json()).data.items.find(g=>g.id===target).account_count,width===1280?3:2);
        const headers={Authorization:`Bearer ${token}`};
        const members=async id=>{
          const r=await page.request.get(base+'/api/v1/admin/accounts?group='+id,{headers});
          assert.equal(r.status(),200);
          return (await r.json()).data.items.map(a=>a.id).sort();
        };
        assert.deepEqual(await members(left),[accounts.shared,accounts.left].sort());
        assert.deepEqual(await members(right),[accounts.shared,accounts.right].sort());
        assert.deepEqual(await members(target),(width===1280?[accounts.left,accounts.shared,accounts.right]:[accounts.shared,accounts.right]).sort());
        await open();
        await selector.waitFor();
        assert.equal(await selected.count(),0);
        console.log(`PASS: original copy selector, target replacement and exact source memberships at ${width}px`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
