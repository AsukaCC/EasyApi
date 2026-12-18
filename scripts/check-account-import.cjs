const assert = require('node:assert/strict');
const { randomUUID } = require('node:crypto');

module.exports = async function checkAccountImport(page, endpoint, password) {
  // Exercise a returning administrator; the separate first-use tour owns the pointer while active.
  await page.evaluate(() => {
    const u = JSON.parse(localStorage.getItem('auth_user'));
    localStorage.setItem(`admin_guide_${u.id}_${u.role}_v4_interactive`, 'true');
  });
  const path = '/api/v1/admin/accounts';
  const response = suffix => page.waitForResponse(r => new URL(r.url()).pathname === path + suffix);
  const name = 'Browser account fixture';
  const row = {name, type:'apikey', platform:'openai', credentials:{api_key:randomUUID()}, proxy_key:randomUUID()};
  const files = [
    {proxies:[{proxy_key:row.proxy_key,name:'Fixture proxy',protocol:'https',port:443,host:'fixture.invalid'}],accounts:[]},
    {type:'sub2api-data',version:1,proxies:[],accounts:[row,{...row,proxy_key:'missing'}]},
  ].map((data,i)=>({name:`fixture-${i}.json`,mimeType:'application/json',buffer:Buffer.from(JSON.stringify(data))}));
  const first=response('');await page.setViewportSize({width:1280,height:900});await page.goto(endpoint+'/admin/accounts');assert.equal((await first).status(),200);
  const receipts=[];const stamps=[];
  for (const width of [1280,390]) {
    await page.setViewportSize({width,height:width===390?844:900});
    await page.locator('.views-admin-accounts-view__action[aria-expanded]').click();
    await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-4)').click();
    await page.locator('#import-data-form input[type=file]').setInputFiles(files);
    const done=response('/data');await page.locator('button[form=import-data-form]').click();
    const res=await done;assert.equal(res.status(),200);
    stamps.push(res.request().postDataJSON().data.exported_at);
    const report=(await res.json()).data;assert.equal(report.account_failed,1);assert.equal(report.account_created,1);assert.equal(report.proxy_created,1);receipts.push(report);
    await page.locator('#import-data-form').getByText(/#2.*proxy_key/).waitFor();
    const refresh=response('');await page.locator('.components-admin-account-import-data-modal__panel-14 .btn-secondary').click();
    const records=(await (await refresh).json()).data;assert.equal(records.total,1);assert.equal(records.items[0].name,name);
    assert.equal(records.items[0].credentials_status.has_api_key,true);assert(!JSON.stringify(records).includes(row.credentials.api_key));
    await page.getByText(name,{exact:true}).first().waitFor();
  }
  assert.deepEqual(receipts[0],receipts[1]);assert.notEqual(stamps[0],stamps[1]);
  for (const include of [true,false]) {
    await page.setViewportSize({width:include?390:1280,height:include?844:900});
    if(!include) await page.locator('.views-admin-accounts-view__field-2').first().check();
    await page.locator('.views-admin-accounts-view__action[aria-expanded]').click();
    await page.locator('.dropdown-item:has(.views-admin-accounts-view__text-5)').click();
    const checkbox=page.locator('.views-admin-accounts-view__field-3');
    assert(await checkbox.isChecked());if(!include) await checkbox.uncheck();
    const downloaded=page.waitForEvent('download'); const responsePromise=response('/data');
    await page.locator('.confirm-dialog__button--confirm').click();
    const res=await responsePromise;assert.equal(res.status(),200);assert.match(res.headers()['cache-control'],/no-store/);
    assert.equal(new URL(res.url()).searchParams.has('ids'),!include);
    const download=await downloaded;
    try {
      assert.match(download.suggestedFilename(),/^easysub2api-account-.*\.json$/);
      const chunks=[];for await(const chunk of await download.createReadStream()) chunks.push(chunk);
      const data=JSON.parse(Buffer.concat(chunks));assert.equal(data.accounts.length,1);
      assert(data.accounts[0].credentials.api_key===row.credentials.api_key);assert.equal(data.proxies.length,Number(include));
      assert.equal('proxy_key' in data.accounts[0],include);if(include) assert(data.proxies[0].proxy_key===data.accounts[0].proxy_key);
    } finally {await download.delete();}
  }
  console.log('PASS: original mobile and desktop backup downloads, selection and proxy exclusion');
  await require('./check-account-step-up.cjs')(page,endpoint,password);
  console.log('PASS: original account import, multi-file merge, row error, list refresh and mobile replay');
};
