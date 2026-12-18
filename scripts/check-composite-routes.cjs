// Exercise the unmodified group dialog against a disposable loopback server.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base,token,user,id,name,seedId}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const groups='/api/v1/admin/groups', api=groups+'/'+id+'/composite-routes';
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  const archived=[], live=[];
  try {
    for (const width of [1280,390]) {
      const page=await browser.newPage({viewport:{width,height:844},hasTouch:width===390,locale:'zh-CN',serviceWorkers:'block'});
      page.setDefaultTimeout(8000);
      try {
        await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
        await page.goto(base+'/login');
        await page.evaluate(({token,user})=>{
          localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
        },{token,user});
        const wait=(path,method)=>page.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()===method);
        await Promise.all([wait(groups,'GET'),page.goto(base+'/admin/groups')]);
        await Promise.all([wait(groups,'GET'),page.locator('.groups-toolbar input[type=text]').fill(name)]);
        const row=width===1280?page.locator(`tr[data-row-id="${id}"]`):page.locator('.data-table__mobile-card').filter({has:page.getByText(name,{exact:true})});
        const open=async()=>{const [r]=await Promise.all([wait(api,'GET'),row.locator('.views-admin-groups-view__action-4').click()]);assert.equal(r.status(),200);return (await r.json()).data;};
        const prior=await open();
        if(seedId){const seed=prior.find(r=>r.id===seedId);assert(seed && seed.notes==='' && seed.public_model==='legacy-admin-route');}
        const panel=page.locator('.views-admin-groups-view__panel-85:visible'), form=panel.locator('form'), publicInput=form.locator('input[required]');
        const up=form.locator('[placeholder="gpt-5"]'), save=form.locator('[type=submit]'), p=panel.locator('.views-admin-groups-view__panel-96');
        const submit=async(method,path)=>{const [res,list]=await Promise.all([wait(path,method),wait(api,'GET'),save.click()]);assert.equal(res.status(),method==='POST'?201:200);assert.equal(list.status(),200);return (await res.json()).data;};
        const probe=async(model)=>{await p.locator('input').fill(model);const [r]=await Promise.all([wait(api+'/preview','POST'),p.locator('input').press('Enter')]);assert.equal(r.status(),200);return (await r.json()).data;};
        const alias=`ui-alias-${width}`;await publicInput.fill(alias);const created=await submit('POST',api);
        const item=api+'/'+created.id;
        // The default upstream equals the public name; select by the dedicated public-name cell.
        const entry=panel.locator('tbody tr').filter({has:page.locator('.views-admin-groups-view__panel-88',{hasText:alias})});
        await entry.locator('.views-admin-groups-view__action-19').click();
        await up.fill('provider-model-'+width);await form.locator('textarea').fill('ui-'+width);
        const updated=await submit('PUT',item);assert.equal(updated.id,created.id);
        const decision=await probe(alias);assert.equal(decision.route.id,created.id);assert.equal(decision.upstream_model,updated.upstream_model);
        await p.locator('.views-admin-groups-view__panel-101').filter({hasText:updated.upstream_model}).waitFor();
        page.once('dialog',d=>d.dismiss());await entry.locator('.views-admin-groups-view__action-20').click();await entry.waitFor();
        page.once('dialog',d=>d.accept());const [deleted]=await Promise.all([wait(item,'DELETE'),wait(api,'GET'),entry.locator('.views-admin-groups-view__action-20').click()]);
        assert.equal(deleted.status(),200);await entry.waitFor({state:'detached'});assert.equal((await probe(alias)).matched,false);archived.push(created.id);
        await publicInput.fill(alias+'-kept');live.push((await submit('POST',api)).id);
        await page.locator('.views-admin-groups-view__panel-102 button').click();const refreshed=await open();
        assert(live.every(id=>refreshed.some(r=>r.id===id)));assert(!refreshed.some(r=>archived.includes(r.id)));
        console.error(`PASS: original composite route CRUD and preview at ${width}px`);
      } finally {await page.close();}
    }
  } finally {await browser.close();}
  console.log(JSON.stringify({group:id,live,archived}));
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
