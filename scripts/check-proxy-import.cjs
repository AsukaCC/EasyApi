const assert = require('node:assert/strict');

module.exports = async function checkProxyImport(page,endpoint) {
  const path = '/api/v1/admin/proxies';
  const response = suffix => page.waitForResponse(r => new URL(r.url()).pathname === path + suffix);
  const fixture = {name:'Browser fixture',host:'browser.invalid',port:1080,protocol:'socks5h'};
  const submit = async rows => {
    await page.getByRole('button',{name:/^(导入|Import)$/i}).click();
    await page.locator('#import-proxy-data-form input[type=file]').setInputFiles({name:'fixture.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify({accounts:[],proxies:rows}))});
    const got=response('/data');await page.locator('button[form=import-proxy-data-form]').click();
    const res=await got;assert.equal(res.status(),200);return (await res.json()).data;
  };
  const loaded=response('');await page.setViewportSize({width:1280,height:900});await page.goto(endpoint+'/admin/proxies');assert.equal((await loaded).status(),200);
  const first=await submit([fixture,{...fixture,name:'invalid',port:0}]);
  assert.equal(first.proxy_created,1);assert.equal(first.proxy_failed,1);
  await page.locator('#import-proxy-data-form').getByText(/#2.*port/).waitFor();
  const refresh=response('');await page.locator('.components-admin-proxy-import-data-modal__panel-14 .btn-secondary').click();assert.equal((await refresh).status(),200);
  await page.getByText(fixture.name,{exact:true}).first().waitFor();
  const refreshed=response('');await page.reload();assert.equal((await refreshed).status(),200);
  await page.setViewportSize({width:390,height:844});
  const again=await submit([fixture]);assert.equal(again.proxy_created,0);assert.equal(again.proxy_reused,1);
  await page.locator('#import-proxy-data-form').waitFor({state:'hidden'});
  console.log('PASS: original admin proxy import, per-row error, list reload and mobile retry');
};
