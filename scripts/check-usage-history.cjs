// Real panel login and APIs; the only allowed browser origin is the disposable server.
const {chromium} = require('playwright');
const {readFileSync} = require('node:fs');
const assert = require('node:assert/strict');
async function run() {
  const {base,admin,expectedModel}=JSON.parse(readFileSync(0,'utf8'));
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN});
  let adminToken;
  async function setVisibility(enabled) {
    const context=await browser.newContext();
    try {
      assert(adminToken);
      const r=await context.request.put(base+'/api/v1/admin/settings',{headers:{authorization:'Bearer '+adminToken},data:{allow_user_view_error_requests:enabled}});
      assert.equal(r.status(),200);
    } finally {await context.close();}
  }
  try {
    for (const width of [1280,390]) for (const owns of [true,false]) {
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',timezoneId:'Asia/Shanghai',serviceWorkers:'block'});
      await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      const on=path=>page.waitForResponse(r=>new URL(r.url()).pathname===path);
      await page.goto(base+'/login');
      await page.locator('#email').fill(owns?admin.email:'reader@example.test');
      await page.locator('#password').fill(admin.password);
      const login=on('/api/v1/auth/login'); await page.locator('button[type="submit"]').click();
      const session=(await (await login).json()).data,identity=session.user;
      assert.equal(identity.role,owns?'admin':'user');
      if(owns) adminToken=session.access_token;
      await page.waitForURL(/\/dashboard(?:\?.*)?$/);
      const replies=Promise.all(['','/stats','/dashboard/models','/dashboard/snapshot-v2'].map(p=>on('/api/v1/usage'+p)));
      await page.goto(base+'/usage');
      const [list,stats,models,snap]=await Promise.all((await replies).map(async r=>{assert.equal(r.status(),200);return (await r.json()).data;}));
      assert.equal(list.total,owns?2:0); assert.equal(stats.total_actual_cost,owns?.0008:0);
      if(owns && expectedModel){assert(list.items.every(r=>r.model===expectedModel));await page.getByText(expectedModel,{exact:true}).first().waitFor();}
      assert(!('models' in snap)); assert.equal(models.start_date,snap.start_date); assert.equal(models.end_date,snap.end_date);
      for (const rows of [models.models,snap.trend,snap.groups]) {
        assert.equal(rows.reduce((n,r)=>n+r.requests,0),list.total);
        assert.equal(rows.reduce((n,r)=>n+r.total_tokens,0),owns?240:0);
        assert.equal(rows.reduce((n,r)=>n+r.actual_cost,0),stats.total_actual_cost);
        if(!owns) assert.equal(rows.length,0);
      }
      const keyCell=page.locator('.components-admin-usage-usage-table__text-5').filter({hasText:'fixture'});
      if(owns) {await keyCell.first().waitFor();assert.equal(await keyCell.count(),2);} else {await page.waitForLoadState('networkidle');assert.equal(await keyCell.count(),0);}
      const [response]=await Promise.all([on('/api/v1/usage/errors'),page.getByRole('button',{name:/^(错误请求|Error Requests)$/}).click()]);
      assert.equal(response.status(),200);const errors=(await response.json()).data;
      if(owns){
        const row=errors.items.find(r=>r.status_code===429 && r.category==='upstream');assert(row);
        const [opened]=await Promise.all([on('/api/v1/usage/errors/'+row.id),page.locator('.components-user-user-error-requests-table__text-7').filter({hasText:/^429$/}).first().click()]);
        assert.equal(opened.status(),200);const pre=page.locator('.components-user-user-error-detail-modal__pre');await pre.waitFor();assert.deepEqual(JSON.parse(await pre.innerText()),{error:{type:'rate_limit_error'}});
      }else{assert.equal(errors.total,0);assert.equal(errors.items.length,0);}
      if(!owns && width===390){
        await setVisibility(false);
        try {
          const [publicSettings,usage]=await Promise.all([on('/api/v1/settings/public'),on('/api/v1/usage'),page.reload()]);
          assert.equal((await publicSettings.json()).data.allow_user_view_error_requests,false);
          assert.equal(usage.status(),200);
          await page.getByRole('button',{name:/^(刷新|Refresh)$/}).waitFor();
          assert.equal(await page.getByRole('button',{name:/^(错误请求|Error Requests)$/}).count(),0);
          const denied=await page.request.get(base+'/api/v1/usage/errors',{headers:{authorization:'Bearer '+session.access_token}});
          assert.equal(denied.status(),403);
        } finally {await setVisibility(true);}
      }
      await page.close();
    }
    console.log('PASS: original /usage rows and charts, owner-scoped error tab and redacted 429 detail for desktop and mobile; disabling hides the tab and denies the reader API');
  } finally {await browser.close();}
}
run().catch(e=>{console.error('Usage history UI check failed:',e.message);process.exitCode=1;});
