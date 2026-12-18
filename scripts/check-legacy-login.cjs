// Invoked by smoke-legacy-users.py. Only synthetic fixture credentials arrive via stdin.
const {chromium} = require('playwright');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const assert = require('node:assert/strict');

function authRequest(socketPath, req, url) {
  return new Promise((resolve,reject) => {
    const out = http.request({socketPath,path:url.pathname+url.search,method:req.method(),
      headers:{'content-type':'application/json', authorization:req.headers().authorization || ''}}, res => {
      const parts = [];
      res.on('error', reject).on('data', chunk => parts.push(chunk)).on('end', () => resolve({
        status:res.statusCode,contentType:'application/json',body:Buffer.concat(parts)}));
    });
    out.on('error',reject).end(req.postDataBuffer());
  });
}

async function main() {
  const {socket,endpoint,id,password,access,keys,usage} = JSON.parse(fs.readFileSync(0,'utf8'));
  const dist = path.resolve(__dirname,'../frontend/dist');
  if (endpoint) assert(/^http:\/\/127\.0\.0\.1:\d+$/.test(endpoint) && !socket);
  const origin = endpoint || 'http://rehearsal.invalid';
  const browser = await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN});
  try {
    const page = await browser.newPage({locale:'zh-CN', serviceWorkers:'block'});
    await page.route('**/*', async route => {
      const req = route.request(), url = new URL(req.url());
      if (url.origin!==origin) return route.abort();
      if (endpoint) return route.continue();
      if (url.pathname.startsWith('/api/v1/auth/') || (access && url.pathname.startsWith('/api/v1/groups/')) || (keys && /^\/api\/v1\/keys(?:\/|$)/.test(url.pathname))) return route.fulfill(await authRequest(socket,req,url));
      // Only boot metadata is stubbed: no other API is granted access to the rehearsal.
      if (url.pathname==='/setup/status') return route.fulfill({json:{code:0,data:{needs_setup:false}}});
      if (url.pathname==='/api/v1/settings/public') return route.fulfill({json:{code:0,data:{site_name:'EasyApi'}}});
      if (req.isNavigationRequest()) return route.fulfill({path:path.join(dist,'index.html')});
      if (/^\/assets\/[\w.-]+$/.test(url.pathname) || url.pathname==='/logo.svg') {
        return route.fulfill({path:path.join(dist,url.pathname)});
      }
      return route.fulfill({status:404});
    });
    await page.goto(origin+'/login');
    await page.locator('#email').fill('normal@example.test');
    await page.locator('#password').fill(password);
    const reply = page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/login');
    await page.locator('button[type="submit"]').click();
    const login = await reply;
    assert.equal(login.status(),200);
    assert.equal((await login.json()).data.user.id,id);
    await page.waitForURL(origin+'/dashboard');
    await page.waitForLoadState('networkidle');
    const me = page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/me');
    await page.reload();
    const profile = (await (await me).json()).data;
    assert.equal(profile.id,id);
    assert.equal(profile.role,'user');
    if (access) {
      await page.evaluate(id=>localStorage.setItem(`user_guide_${id}_user_v4_interactive`,'true'),id);
      const replies=Promise.all(['available','rates'].map(kind=>page.waitForResponse(r=>new URL(r.url()).pathname===`/api/v1/groups/${kind}`)));
      await page.goto(origin+'/keys');
      for (const r of await replies) assert.equal(r.status(),200);
      if (keys) {
        await page.getByText('legacy-personal-budget',{exact:true}).first().waitFor();
        await page.getByText('legacy-expired',{exact:true}).first().waitFor();
        for (const hidden of ['legacy-removed','legacy-paused','legacy-archived-owner']) assert.equal(await page.getByText(hidden,{exact:true}).count(),0);
        console.log('PASS: original Vue key list shows the migrated owner’s keys but not deleted or other-owner keys');
      }
      await page.locator('[data-tour="keys-create-btn"]').click();
      const choices=page.locator('[data-tour="key-form-group"] label');
      const own=choices.filter({hasText:'reader-only'});
      await own.click();
      assert(await own.locator('input').isChecked());
      assert.equal(await choices.filter({hasText:'migration-private'}).count(),0);
      assert.equal(await choices.filter({hasText:'migration-plan'}).count(),0);
      assert.match(await choices.filter({hasText:'migration-catalog'}).innerText(), /2(?:\.0+)?\s*[x×]|[x×]\s*2(?:\.0+)?/i);
      console.log('PASS: migrated user sees and selects only entitled groups in the original Vue Key form');
    }
    if (usage) {
      assert(endpoint);
      for (const width of [1280,390]) {
        await page.setViewportSize({width,height:844});
        const replies=Promise.all(['','/stats','/dashboard/models','/dashboard/snapshot-v2'].map(s=>page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/usage'+s)));
        await page.goto(origin+'/usage');
        const [list,stats,models,snap]=await Promise.all((await replies).map(async r=>{assert.equal(r.status(),200);return (await r.json()).data;}));
        assert(list.items.some(v=>v.model==='client-alias' && v.cache_read_tokens===6));
        assert.equal(stats.total_tokens,20);assert.equal(models.models.find(r=>r.model==='client-alias').cost,1e-10);
        assert.equal(snap.trend.reduce((n,r)=>n+r.total_tokens,0),20);
        await page.getByText('client-alias',{exact:true}).first().waitFor();
        const wait=p=>page.waitForResponse(r=>new URL(r.url()).pathname===p);
        const [errPage]=await Promise.all([wait('/api/v1/usage/errors'),page.getByRole('button',{name:/^(错误请求|Error Requests)$/}).click()]);
        assert.equal(errPage.status(),200);
        const row=(await errPage.json()).data.items.find(v=>v.status_code===429 && v.model==='old-client-model');assert(row);
        const [detail]=await Promise.all([wait('/api/v1/usage/errors/'+row.id),page.getByText('429',{exact:true}).first().click()]);
        assert.equal(detail.status(),200);
        const pre=page.locator('.components-user-user-error-detail-modal__pre');await pre.waitFor();
        assert.deepEqual(JSON.parse(await pre.innerText()),{error:{type:'rate_limit_error'}});
      }
      console.log('PASS: restored historical usage and redacted error details in original desktop and mobile Vue page');
    }
    console.log('PASS: original Vue login form and authenticated profile on reload (synthetic migrated user)');
  } finally { await browser.close(); }
}

main().catch(err => {
  // A browser error/stack may contain a password or bearer value. Report only our line number.
  const line = err.stack?.match(/check-legacy-login\.cjs:(\d+):\d+/)?.[1] || 'unknown';
  console.error(`Vue migration login failed: ${err.name} at check-legacy-login.cjs:${line}`);
  process.exitCode=1;
});
