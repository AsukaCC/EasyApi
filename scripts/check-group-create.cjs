// Only return IDs for synthetic groups created in this isolated restore.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base, user, token, left, right, accounts}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  const path = '/api/v1/admin/groups', bindings = {};
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport:{width,height:844},hasTouch:width===390,locale:'zh-CN',serviceWorkers:'block'});
      try {
        page.setDefaultTimeout(10000);
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        await page.goto(base + '/login');
        await page.evaluate(({token,user}) => {
          localStorage.setItem('auth_token',token);
          localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        }, {token,user});
        const response = method => page.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()===method);
        const [list] = await Promise.all([response('GET'),page.goto(base+'/admin/groups')]);
        const groups = (await list.json()).data.items;
        await page.locator('[data-tour="groups-create-btn"]').click();
        const form = page.locator('#create-group-form'), name = 'create-fixture-'+width;
        await form.locator('[data-tour="group-form-name"]').fill(name);
        const sources = width===1280 ? [left,right] : [];
        const expected = width===1280 ? [accounts.shared,accounts.left,accounts.right].sort() : [];
        for (const id of sources) {
          await form.locator('.select-trigger').filter({hasText:'选择分组以复制其账号'}).click();
          await page.getByRole('option').filter({hasText:groups.find(g=>g.id===id).name+' - '}).click();
        }
        const [write,refresh] = await Promise.all([response('POST'),response('GET'),page.locator('button[form="create-group-form"]').click()]);
        assert.equal(write.status(),200);
        const input = write.request().postDataJSON();
        assert.deepEqual(input.copy_accounts_from_group_ids,sources);
        assert.equal(input.rate_multiplier,1); assert.equal(input.long_context_pricing_enabled,true);
        assert.equal(input.daily_limit_points,null);
        const created = (await write.json()).data;
        assert.match(created.id,/^[a-f\d]{8}-[a-f\d]{4}-7[a-f\d]{3}-[89ab][a-f\d]{3}-[a-f\d]{12}$/);
        assert.equal(created.name,name); assert.equal(created.account_count ?? 0,expected.length);
        const row = (await refresh.json()).data.items.find(g=>g.id===created.id);
        const get = async p => {
          const r=await page.request.get(base+p,{headers:{Authorization:`Bearer ${token}`}});
          assert.equal(r.status(),200); return (await r.json()).data;
        };
        assert.deepEqual(await get(path+'/'+created.id),row);
        assert.equal(row.daily_limit_points,0); assert.equal(row.rate_multiplier,1);
        assert.equal(row.long_context_pricing_enabled,true); assert.equal(row.account_count ?? 0,expected.length);
        const members = await get('/api/v1/admin/accounts?group='+created.id);
        assert.equal(members.total,expected.length); assert.deepEqual(members.items.map(a=>a.id).sort(),expected);
        const displayed = width===1280 ? page.locator(`tr[data-row-id="${created.id}"]`) : page.locator('.data-table__mobile-card').filter({has:page.getByText(name,{exact:true})});
        await displayed.locator('button.views-admin-groups-view__action-2').click();
        const edit = page.locator('#edit-group-form');
        assert.equal(await edit.locator('[data-tour="edit-group-form-name"]').inputValue(),name);
        await edit.locator('.select-trigger').filter({hasText:'选择分组以复制其账号'}).waitFor();
        assert.equal(await edit.locator('.views-admin-groups-view__text-17').count(),0);
        bindings[created.id] = expected;
        console.error(`PASS: original create form at ${width}px; ${expected.length} exact members, reload and reopen`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
  console.log(JSON.stringify(bindings));
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
