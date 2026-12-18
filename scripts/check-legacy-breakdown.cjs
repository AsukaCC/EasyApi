// Restored, disposable PG-derived fixture only. The already MFA-verified session arrives via stdin.
const {chromium}=require('playwright');
const {readFileSync}=require('node:fs');
const assert=require('node:assert/strict');

async function run(){
  const {base,adminToken,profile,groupId,ordinaryId,archivedId}=JSON.parse(readFileSync(0,'utf8'));
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);assert.equal(profile.role,'admin');
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for(const width of [1280,390]){
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
      try{
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({t,u})=>{localStorage.setItem('auth_token',t);localStorage.setItem('auth_user',JSON.stringify(u));localStorage.setItem(`admin_guide_${u.id}_admin_v4_interactive`,'true');},{t:adminToken,u:profile});
        const wait=p=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/dashboard/'+p);
        const [snap]=await Promise.all([wait('snapshot-v2'),page.goto(base+'/admin/usage/users')]);
        assert.equal(snap.status(),200);
        const group=(await snap.json()).data.groups.find(r=>r.group_id===groupId);
        assert(group); assert.equal(group.total_tokens,20);assert.equal(group.requests,1);assert.equal(group.actual_cost,0);
        const chart=page.locator('.components-charts-group-distribution-chart__table');
        const row=chart.locator('.components-charts-group-distribution-chart__cell').getByText(group.group_name,{exact:true});
        const [res]=await Promise.all([wait('user-breakdown'),row.click()]);assert.equal(res.status(),200);
        const q=new URL(res.url()).searchParams;assert.equal(q.get('scope'),'regular');assert.equal(q.get('group_id'),groupId);
        const [user,...rest]=(await res.json()).data.users;assert.equal(rest.length,0);assert.equal(user.user_id,ordinaryId);
        for(const k of ['requests','actual_cost','account_cost','cost','total_tokens'])assert.equal(user[k],group[k]);
        assert.equal(user.cache_tokens,10);
        const cells=chart.locator('.components-charts-user-breakdown-sub-table__row td');await cells.first().waitFor();
        assert.equal(await cells.first().getAttribute('title'),'normal@example.test');assert.equal(await cells.nth(2).textContent(),'20');
        await row.click();await cells.first().waitFor({state:'hidden'});
        await require('./check-home-users.cjs')(page,base,ordinaryId);
        const directory=tail=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/users'+tail);
        await page.evaluate(()=>localStorage.setItem('user-visible-filters',JSON.stringify(['group','apiKeyGroup'])));
        const [current]=await Promise.all([directory(''),page.goto(base+'/admin/users')]);
        assert.equal(current.status(),200);
        const live=(await current.json()).data;assert.equal(live.total,3);assert.equal(live.items.length,3);
        function ratesByOwner(items){return Object.fromEntries(items.filter(u=>Object.hasOwn(u,'group_rates')).map(u=>[u.id,u.group_rates]));}
        assert.deepEqual(ratesByOwner(live.items),{[profile.id]:{[groupId]:0},[ordinaryId]:{[groupId]:0.1234}});
        const triggers=page.locator('.views-admin-users-view__panel-5 .select-trigger');
        await triggers.nth(0).click(); const options=page.getByRole('listbox');
        await options.getByRole('option',{name:'reader-only',exact:true}).waitFor();
        assert.equal(await options.getByRole('option',{name:'disabled-access-fixture',exact:true}).count(),0);
        const [granted]=await Promise.all([directory(''),options.getByRole('option',{name:'reader-only',exact:true}).click()]);
        assert.equal(new URL(granted.url()).searchParams.get('group_name'),'reader-only');assert.deepEqual((await granted.json()).data.items.map(u=>u.id),[ordinaryId]);
        await triggers.nth(1).click();await options.getByRole('option',{name:'disabled-access-fixture',exact:true}).waitFor();
        assert.equal(await options.getByRole('option',{name:'archived-access-fixture',exact:true}).count(),0);
        const [keyGroup]=await Promise.all([directory(''),options.getByRole('option',{name:'migration-catalog',exact:true}).click()]);
        assert.equal(new URL(keyGroup.url()).searchParams.get('api_key_group_id'),groupId);assert.deepEqual((await keyGroup.json()).data.items.map(u=>u.id),[ordinaryId]);
        const [archive]=await Promise.all([directory('/archived'),page.locator('[data-test="open-archived-users"]').click()]);
        assert.equal(archive.status(),200);
        const archived=(await archive.json()).data.items;assert.equal(archived.length,3);
        assert.deepEqual(ratesByOwner(archived),{[archivedId]:{[groupId]:1.2345}});
        const occupied=archived.filter(u=>u.email===profile.email);assert.equal(occupied.length,1);assert.notEqual(occupied[0].id,profile.id);
        await page.locator('.archived-users__table').getByText(profile.email,{exact:true}).waitFor();
        const [denied]=await Promise.all([directory('/'+occupied[0].id+'/restore'),page.locator('.archived-users__table tr').filter({hasText:profile.email}).getByRole('button').click()]);
        assert.equal(denied.status(),409);assert.equal((await denied.json()).reason,'EMAIL_EXISTS');
        await page.locator('.archived-users__table').getByText(profile.email,{exact:true}).waitFor();
        for(const [id,deleted] of [[profile.id,false],[occupied[0].id,true]]){
          const usage=page.waitForResponse(r=>{const u=new URL(r.url());return u.pathname==='/api/v1/admin/usage'&&u.searchParams.get('user_id')===id});
          const [detail,logs]=await Promise.all([directory('/'+id),usage,page.goto(base+'/admin/usage?user_id='+id)]);
          assert.equal(detail.status(),200);assert.equal(new URL(detail.url()).searchParams.get('include_deleted'),'true');
          const viewed=(await detail.json()).data;assert.equal(viewed.id,id);assert.equal(viewed.email,profile.email);assert.equal(Boolean(viewed.deleted_at),deleted);
          assert.equal(logs.status(),200);assert((await logs.json()).data.items.every(v=>v.user_id===id));
          await page.waitForFunction(email=>document.querySelector('.components-admin-usage-usage-filters__panel-3 input')?.value===email,profile.email);
        }
      } finally {await page.close();}
    }
    console.log('PASS: restored desktop/mobile admin usage drill-down, directory and archive rate responses by owner, archive conflict and same-email detail by UUID');
  } finally {await browser.close();}
}
run().catch(e=>{console.error(e.message);process.exitCode=1;});
