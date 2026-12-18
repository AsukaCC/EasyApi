// Only isolated Docker fixtures: admin credentials are passed through stdin, never saved.
const assert = require('node:assert/strict');
const {readFileSync, mkdirSync} = require('node:fs');
const {join} = require('node:path');
const {chromium} = require('playwright');

async function run() {
  const {base,admin}=JSON.parse(readFileSync(0,'utf8'));
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const before=process.argv.includes('--before');
  const screenshots=before||process.argv.includes('--screenshots');
  const dest=join(__dirname,'../docs/evidence/receipt-review'); if(screenshots)mkdirSync(dest,{recursive:true});
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  const path='/api/v1/admin/usage/reconciliation';
  let current='login';
  try {
    for(const width of [1280,390]) for(const isAdmin of before?[true]:[true,false]) {
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',reducedMotion:'reduce',serviceWorkers:'block'});
      try {
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        const response=p=>page.waitForResponse(r=>new URL(r.url()).pathname===p);
        await page.goto(base+'/login');
        await page.locator('#email').fill(isAdmin?admin.email:'reader@example.test');
        await page.locator('#password').fill(admin.password);
        const login=response('/api/v1/auth/login'); await page.locator('button[type=submit]').click();
        const session=(await (await login).json()).data;
        assert.equal(session.user.role,isAdmin?'admin':'user');
        await page.waitForURL(/\/dashboard(?:\?.*)?$/);
        await page.evaluate(u=>localStorage.setItem(`${u.role==='admin'?'admin':'user'}_guide_${u.id}_${u.role}_v4_interactive`,'true'),session.user);
        await page.goto(base+'/admin/usage');
        const entry=page.getByRole('button',{name:/^(消费核对|Charge reconciliation)$/});
        if(!isAdmin){
          await page.waitForURL(u=>u.pathname!=='/admin/usage');
          assert.equal(await entry.count(),0);
          const denied=await page.request.get(base+path,{headers:{authorization:'Bearer '+session.access_token}});
          assert.equal(denied.status(),403);
          for(const uri of ['/api/v1/admin/usage','/api/v1/admin/accounts/admin-usage/stats','/api/v1/admin/dashboard/models','/api/v1/admin/dashboard/snapshot-v2','/api/v1/admin/dashboard/user-breakdown','/api/v1/admin/dashboard/users-ranking','/api/v1/admin/dashboard/users-trend']){
            assert.equal((await page.request.get(base+uri,{headers:{authorization:'Bearer '+session.access_token}})).status(),403);
          }
          continue;
        }
        const toolbar=page.locator('.views-admin-usage-view__panel-3');await toolbar.waitFor();
        await toolbar.scrollIntoViewIfNeeded();await page.waitForLoadState('networkidle');
        const layout=width===390?'mobile':'desktop';
        assert.equal(await entry.count(),before?0:1);
        if(screenshots)await toolbar.screenshot({path:join(dest,`${before?'before':'after'}-${layout}.png`),animations:'disabled'});
        if(before)continue;
        async function action(label,fn){current=layout+': '+label;const pendingResponse=response(path);pendingResponse.catch(()=>{});await fn();const res=await pendingResponse;assert.equal(res.status(),200);assert.equal(res.headers()['cache-control'],'no-store');return (await res.json()).data.items;}
        const pending=await action('open',()=>entry.click({timeout:8000}));assert.equal(pending.length,1);assert.equal(pending[0].assessment,'unconfirmed');
        const dialog=page.getByRole('dialog',{name:/消费核对|Charge reconciliation/});
        await dialog.getByText(pending[0].request_id,{exact:true}).click();
        assert.equal(await dialog.locator('dd').filter({hasText:/^(无记录|Not recorded)$/}).count(),6);
        const paid=await action('filter',()=>dialog.locator('select').selectOption('settled'));assert.equal(paid.length,2);
        assert(paid.every(r=>r.wallet_debit==='-0.00040000'&&r.assessment==='matched'));
        const target=paid[0].request_id;
        await dialog.locator('input').fill(target);
        const found=await action('request lookup',()=>dialog.locator('button[type=submit]').click({timeout:8000}));assert.deepEqual(found,[paid[0]]);
        await dialog.getByText(target,{exact:true}).click();
        await dialog.getByText('-0.00040000',{exact:true}).waitFor();
        assert.equal(await dialog.locator('dd').filter({hasText:/^0\.00040000$/}).count(),2);
        const panel=dialog.locator('.modal-content'); const box=await panel.boundingBox();
        assert(box.x>=0 && box.x+box.width<=width+1);
        if(screenshots)await panel.screenshot({path:join(dest,`detail-${layout}.png`),animations:'disabled'});
        current=layout+': close';
        await dialog.getByRole('button',{name:/^(关闭|Close)$/}).click({timeout:8000});
        await dialog.waitFor({state:'hidden'});
        for(const [route,scope,n] of [['','all',2],['/users','regular',0],['/admin','admin',2]]){
          current=`${layout}: ${scope} usage`;
          const api=scope==='admin'?'/api/v1/admin/accounts/admin-usage':'/api/v1/admin/usage';
          const models='/api/v1/admin/dashboard/models',snapshot='/api/v1/admin/dashboard/snapshot-v2';
          const [list,stats,modelRes,snapRes]=await Promise.all([response(api),response(api+'/stats'),response(models),response(snapshot),page.goto(base+'/admin/usage'+route)]);
          for(const res of [list,stats,modelRes,snapRes]){
            assert.equal(res.status(),200);assert.equal(new URL(res.url()).searchParams.get('scope'),scope);
          }
          const data=(await list.json()).data, totals=(await stats.json()).data;
          assert.equal(data.total,n);assert.equal(totals.total_requests,n);assert.equal(totals.total_actual_cost,n*0.0004);
          assert.equal(new URL(modelRes.url()).searchParams.get('model_source'),'requested');
          const requested=(await modelRes.json()).data.models,snap=(await snapRes.json()).data;
          const fields=[['requests','total_requests'],['total_tokens','total_tokens'],['cost','total_cost'],['actual_cost','total_actual_cost']];
          function reconcile(rows,withAccount){
            for(const [k,t] of withAccount?[...fields,['account_cost','total_account_cost']]:fields){
              assert.equal(rows.reduce((s,r)=>s+r[k],0),totals[t],`${scope}: ${k}`);
            }
          }
          reconcile(requested,true);reconcile(snap.groups||[],true);reconcile(snap.trend||[],false);
          async function drill(click,params){
            const [res]=await Promise.all([response('/api/v1/admin/dashboard/user-breakdown'),click()]);
            assert.equal(res.status(),200);const query=new URL(res.url()).searchParams;
            for(const [k,v] of Object.entries({...params,scope}))assert.equal(query.get(k),v);
            const rows=(await res.json()).data.users;reconcile(rows,true);
            assert.deepEqual(rows.map(r=>r.email),n?[admin.email]:[]);
            return rows;
          }
          const owners=page.locator('.components-admin-usage-usage-table__action-2');
          if(n){
            await owners.first().waitFor();assert.deepEqual(await owners.allTextContents(),Array(n).fill(admin.email));
            await page.locator('.components-charts-group-distribution-chart__table').waitFor();
            const labels=page.locator('.components-charts-model-distribution-chart__table td[title]');
            const checkLabels=async rows=>{
              await labels.first().waitFor();
              assert.deepEqual((await labels.evaluateAll(ns=>ns.map(n=>n.title))).sort(),rows.map(r=>r.model).sort());
            };
            await checkLabels(requested);
            const buttons=page.locator('.components-charts-model-distribution-chart__panel-4').first().locator('button');
            for(const [i,source] of [[1,'upstream'],[2,'mapping']]){
              const [res]=await Promise.all([response(models),buttons.nth(i).click()]);
              assert.equal(res.status(),200);const q=new URL(res.url()).searchParams;
              assert.equal(q.get('model_source'),source);assert.equal(q.get('scope'),scope);
              const rows=(await res.json()).data.models;reconcile(rows,true);
              if(source==='mapping')assert(rows.every(r=>r.model.includes(' -> ')));
              await checkLabels(rows);
            }
            for(const [kind,selector,params] of [
              ['model',labels.first(),{model_source:'mapping'}],
              ['endpoint',page.locator('.components-charts-endpoint-distribution-chart__cell').first(),{endpoint_type:'inbound',endpoint:'/v1/messages'}],
            ]){
              current=`${layout}: ${scope} ${kind} drill-down`;
              await drill(()=>selector.click(),params);
              const sub=page.locator(`.components-charts-${kind}-distribution-chart__table .components-charts-user-breakdown-sub-table__row`);
              await sub.waitFor();assert.equal(await sub.locator('td').first().getAttribute('title'),admin.email);
              assert.equal(await sub.locator('td').nth(1).textContent(),String(n));
              await selector.click();await sub.waitFor({state:'hidden'});
            }
          }
          else {await page.locator('.components-admin-usage-usage-table__panel-2').waitFor();assert.equal(await owners.count(),0);}
          current=`${layout}: ${scope} ranking`;
          await drill(()=>page.getByTestId('usage-detail-tab').last().click(),{sort_by:'total_tokens',limit:'50'});
          await drill(()=>page.locator('.components-admin-usage-user-token-ranking__heading-3').first().click(),{sort_by:'requests'});
          if(n){
            const [filtered]=await Promise.all([response(api),page.locator('.components-admin-usage-user-token-ranking__row').first().click()]);
            assert.equal(filtered.status(),200);assert.equal(new URL(filtered.url()).searchParams.get('user_id'),session.user.id);
            const details=(await filtered.json()).data;assert.equal(details.total,n);assert(details.items.every(x=>x.user_id===session.user.id));
            await owners.first().waitFor();
          }else await page.locator('.components-admin-usage-user-token-ranking__cell-2').waitFor();
        }
        current=layout+': homepage requests';
        await require('./check-home-users.cjs')(page,base);
      } finally {await page.close();}
    }
    console.log(before?'PASS: original 0024 toolbar screenshots':'PASS: native receipt evidence, all three admin usage pages and user isolation, desktop and mobile');
  } catch(e) {throw Error(`${current}: ${e.message}`);} finally {await browser.close();}
}
run().catch(e=>{console.error(e.message);process.exitCode=1;});
