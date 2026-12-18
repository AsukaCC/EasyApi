// Build the Rust binary and Vue bundle before invoking. Uses only loopback HTTP.
const { chromium } = require('playwright');
const { spawn, execFileSync } = require('node:child_process');
const fs = require('node:fs/promises');
const path = require('node:path');
const os = require('node:os');
const { once } = require('node:events');
const { createInterface } = require('node:readline');
const { randomBytes } = require('node:crypto');
const { createRequire } = require('node:module');
const assert = require('node:assert/strict');

async function main() {
  const baseline = process.argv[2] === '--baseline';
  const guide = process.argv[2] === '--guide';
  const wallet = process.argv[2] === '--wallet';
  const keys = process.argv[2] === '--keys';
  const proxies = process.argv[2] === '--proxies';
  const accounts = process.argv[2] === '--accounts';
  const grants = process.argv[2] === '--user-grants';
  const groups = keys || process.argv[2] === '--groups';
  const mfaBefore = process.argv[2] === '--mfa-before';
  const regular = process.argv[2] === '--mfa-user';
  const mfa = mfaBefore || regular || process.argv[2] === '--mfa';
  const authOnly = guide || mfa || wallet || groups || proxies || accounts || grants || process.argv[2] === '--login';
  const root = path.resolve(__dirname, '..');
  const web = path.join(root, baseline ? '.cache/baseline-ui' : 'frontend/dist');
  await fs.access(path.join(web, 'index.html'));
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'easyapi-ui-'));
  const shots = path.join(root, 'docs/evidence/setup');
  const server = spawn(path.join(root, 'target/debug/easyapi'), [], {env:{...process.env,
    TOTP_ENCRYPTION_KEY:randomBytes(32).toString('hex'), EASYAPI_BIND:'127.0.0.1:0', EASYAPI_WEB_DIR:web, EASYAPI_DATA_DIR:dir}});
  const done = once(server,'exit');
  let browser;
  try {
    const lines=createInterface({input:server.stderr});
    const [line] = await Promise.race([once(lines,'line'),done.then(()=>{throw Error('server exited')})]);
    const match=/^EasyApi listening on (127\.0\.0\.1:\d+)$/.exec(line);
    if(!match) throw Error('Server did not report a loopback listener');
    const endpoint = 'http://' + match[1];
    browser = await chromium.launch({executablePath:process.env.CHROME_BIN,headless:true});
    await fs.mkdir(shots,{recursive:true});
    const page = await browser.newPage({locale:'zh-CN'});
    await page.route('**/*', route => route.request().url().startsWith(endpoint+'/') ? route.continue() : route.abort());
    await page.goto(endpoint+'/setup');
    const form = page.locator(baseline ? 'input[type="number"]' : 'input[type="email"]').first();
    await form.waitFor();
    for (const [name,viewport] of [['desktop',{width:1280,height:900}],['mobile',{width:390,height:844}]]) {
      await page.setViewportSize(viewport);
      assert(await page.evaluate(()=>document.documentElement.scrollWidth <= window.innerWidth));
      if (!authOnly) await page.screenshot({path:path.join(shots,`${baseline?'before':'after'}-${name}.png`),fullPage:true});
    }
    if (!baseline) {
      await form.fill('browser@example.test');
      const password = randomBytes(20).toString('hex');
      for(const input of await page.locator('input[type="password"]').all()) await input.fill(password);
      await page.locator('.btn-primary').click();
      await page.getByText('SQLite',{exact:true}).waitFor();
      const response=page.waitForResponse(r=>r.url()===endpoint+'/setup/install');
      await page.locator('.btn-primary').click();
      assert.equal((await response).status(),200);
      await page.waitForURL(endpoint+'/login');
      const status=await page.request.get(endpoint+'/setup/status');
      assert.equal((await status.json()).data.needs_setup,false);
      if (authOnly) {
        await page.locator('#email').fill('browser@example.test');
        await page.locator('#password').fill(password);
        const login = page.waitForResponse(r => r.url()===endpoint+'/api/v1/auth/login');
        await page.locator('button[type="submit"]').click();
        assert.equal((await login).status(),200);
        await page.waitForURL(url => ['/admin/dashboard','/dashboard'].includes(url.pathname));
        await require('./check-admin-compliance.cjs')(page);
        // Let requests from the previous document finish before subscribing to the reload.
        await page.waitForLoadState('networkidle');
        const me = page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/me');
        await page.reload();
        assert.equal((await (await me).json()).data.role,'admin');
        console.log('PASS: original login form, dashboard navigation, authenticated me on reload');
        if(proxies) await require('./check-proxy-import.cjs')(page,endpoint);
        if(accounts) await require('./check-account-import.cjs')(page,endpoint,password);
        if(grants) {
          const {randomUUID} = require('node:crypto');
          const owner = randomUUID(), group = randomUUID();
          execFileSync('sqlite3',[path.join(dir,'easyapi.sqlite'), `PRAGMA foreign_keys=ON;
            BEGIN;
            INSERT INTO users(id,email,password_hash,role,created_at) SELECT '${owner}','reader@example.test',password_hash,'user','2020-01-01T00:00:00Z' FROM users WHERE role='admin';
            INSERT INTO users(id,email,password_hash,role) VALUES('${randomUUID()}','another@example.test','unused','user');
            INSERT INTO groups(id,name,is_exclusive,admin_config,model_forwarding) SELECT '${group}','reader-only',1,admin_config,model_forwarding FROM groups WHERE name='default';
            INSERT INTO groups(id,name,rate_units,admin_config,model_forwarding) SELECT '${randomUUID()}','migration-catalog',25000,admin_config,model_forwarding FROM groups WHERE name='default';
            INSERT INTO user_allowed_groups(user_id,group_id) VALUES('${owner}','${group}'); COMMIT;`]);
          const normal = await page.request.post(endpoint+'/api/v1/auth/login',{data:{email:'reader@example.test',password}});
          assert.equal(normal.status(),200);
          const adminSession = await page.evaluate(()=>({adminToken:localStorage.getItem('auth_token'),admin:JSON.parse(localStorage.getItem('auth_user'))}));
          await require('./check-user-grants.cjs')({base:endpoint,owner,...adminSession,normalToken:(await normal.json()).data.access_token});
        }
        if(groups) {
          execFileSync('sqlite3',[path.join(dir,'easyapi.sqlite'), `INSERT INTO users(id,email,password_hash,role) SELECT 'reader','reader@example.test',password_hash,'user' FROM users WHERE role='admin'; INSERT INTO groups(id,name,is_exclusive,rate_units) VALUES('00000000-0000-7000-8000-000000000011','Reader group',1,17500); INSERT INTO user_allowed_groups(user_id,group_id) VALUES('reader','00000000-0000-7000-8000-000000000011');`]);
          async function chooser(visible) {
            const got=Promise.all(['available','rates'].map(p=>page.waitForResponse(r=>new URL(r.url()).pathname===`/api/v1/groups/${p}`)));
            await page.goto(endpoint+'/keys');for(const res of await got) assert.equal(res.status(),200);
            await page.locator('[data-tour="keys-create-btn"]').click();
            const choices=page.locator('[data-tour="key-form-group"] label');await choices.first().waitFor();
            assert.equal(await choices.count(),visible?2:1);
            const pick=choices.filter({hasText:visible?'Reader group':'default'});
            if(visible) assert.match(await pick.innerText(),/1\.75/);
            await pick.click();assert(await pick.locator('input').isChecked());
          }
          await page.evaluate(()=>{const u=JSON.parse(localStorage.getItem('auth_user'));if(u)localStorage.setItem(`admin_guide_${u.id}_${u.role}_v4_interactive`,'true')});
          await chooser(false);
          await page.evaluate(()=>{localStorage.clear();localStorage.setItem('user_guide_reader_user_v4_interactive','true')});await page.goto(endpoint+'/login');
          await page.locator('#email').fill('reader@example.test');await page.locator('#password').fill(password);await page.locator('button[type=submit]').click();await page.waitForURL(u=>u.pathname==='/dashboard');
          await page.setViewportSize({width:1280,height:900});await chooser(true);
          console.log('PASS: original key group chooser, mobile admin and desktop user isolation, rate and selection');
          if(keys) {
            const name='Browser lifecycle fixture';
            const reply=(method,url)=>page.waitForResponse(r=>new URL(r.url()).pathname===url && r.request().method()===method);
            await page.locator('[data-tour="key-form-name"]').fill(name);
            const created=reply('POST','/api/v1/keys');await page.locator('[data-tour="key-form-submit"]').click();
            const res=await created;assert.equal(res.status(),200);const id=(await res.json()).data.id;
            const row=page.getByRole('row').filter({hasText:name});await row.waitFor({timeout:15000});
            const listed=reply('GET','/api/v1/keys');await page.reload();assert.equal((await listed).status(),200);
            await row.waitFor({timeout:15000});assert.match(await row.innerText(),/Reader group/);
            await require('./check-key-edits.cjs')({page,endpoint,id,name,row,reply,db:path.join(dir,'easyapi.sqlite')});
            await row.locator('.views-user-keys-view__action-9').click();const deleted=reply('DELETE','/api/v1/keys/'+id);
            await page.locator('.confirm-dialog__button--danger').click();assert.equal((await deleted).status(),200);
            await row.waitFor({state:'hidden',timeout:15000});
            const after=reply('GET','/api/v1/keys');await page.reload();assert.equal((await after).status(),200);
            await page.locator('[data-tour="keys-create-btn"]').waitFor({timeout:15000});
            await page.locator('.data-table__empty, .empty-state').filter({visible:true}).first().waitFor({timeout:15000});assert.equal(await row.count(),0);
            console.log('PASS: original Vue form created a key, reload showed its assigned group, confirmed deletion survived reload');
          }
        }
        if(wallet) {
          const db=path.join(dir,'easyapi.sqlite');
          execFileSync('sqlite3',[db,"UPDATE wallet_balances SET recharge_balance='-15.25000000',bonus_balance='3.00000000',frozen_bonus_balance='5.00000000'; INSERT INTO users(id,email,password_hash,role) SELECT 'reader','reader@example.test',password_hash,'user' FROM users WHERE role='admin'; UPDATE wallet_balances SET bonus_balance='42.75000000' WHERE user_id='reader';"]);
          async function verify(metric) {
            const loaded=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/me');
            await page.goto(endpoint+'/profile');assert.equal((await loaded).status(),200);
            await page.getByTestId('profile-overview-metric-balance').getByText(metric,{exact:false}).waitFor();
          }
          await verify('-12.25');
          await page.evaluate(()=>localStorage.clear());await page.goto(endpoint+'/login');
          await page.locator('#email').fill('reader@example.test');await page.locator('#password').fill(password);
          await page.locator('button[type=submit]').click();await page.waitForURL(url=>url.pathname==='/dashboard');
          await page.setViewportSize({width:1280,height:900});await verify('42.75');
          console.log('PASS: original profile shows the mobile admin overdraft and desktop reader balance');
        }
        if (mfa) {
          await page.evaluate(()=>{
            const u=JSON.parse(localStorage.getItem('auth_user'));
            localStorage.setItem(`admin_guide_${u.id}_${u.role}_v4_interactive`,'true');
          });
          const enabled=await page.evaluate(async()=> (await fetch('/api/v1/admin/settings',{
            method:'PUT',headers:{'content-type':'application/json',authorization:'Bearer '+localStorage.getItem('auth_token')},body:JSON.stringify({totp_enabled:true})})).status);
          assert.equal(enabled,200);
          const email=regular?'reader@example.test':'browser@example.test';
          if(regular) {
            // Seed only the disposable UI fixture; registration is not under test here.
            execFileSync('sqlite3',[path.join(dir,'easyapi.sqlite'),"INSERT INTO users(id,email,password_hash,role) SELECT 'reader','reader@example.test',password_hash,'user' FROM users WHERE role='admin'"]);
            await page.evaluate(()=>{localStorage.clear();localStorage.setItem('user_guide_reader_user_v4_interactive','true');});
            await page.goto(endpoint+'/login');await page.locator('#email').fill(email);await page.locator('#password').fill(password);
            await page.locator('button[type=submit]').click();await page.waitForURL(url=>url.pathname==='/dashboard');
            await page.setViewportSize({width:1280,height:900});
          }
          await page.goto(endpoint+'/profile');
          await page.locator('.components-user-profile-profile-totp-card__panel-2 button.btn-primary').click();
          const modal=page.locator('.components-user-profile-totp-setup-modal__panel');
          const evidence=path.join(root,'docs/evidence/totp');await fs.mkdir(evidence,{recursive:true});
          await modal.locator('input[type=password]').waitFor();
          if(!regular) for(const [label,viewport] of [['desktop',{width:1280,height:900}],['mobile',{width:390,height:844}]]) {
            await page.setViewportSize(viewport);
            await page.screenshot({path:path.join(evidence,`${mfaBefore?'before':'after'}-${label}.png`)});
          }
          if(mfaBefore) {console.log('Captured original empty TOTP password prompt');return;}
          await modal.locator('input[type=password]').fill(password);
          await modal.locator('.btn-primary').click();
          const seed=(await modal.locator('code').innerText()).trim();
          const {TOTP}=createRequire(path.join(root,'frontend/package.json'))('otpauth');
          const authenticator=new TOTP({secret:seed});
          const otp=offset=>authenticator.generate({timestamp:Date.now()+offset*30000});
          async function digits(fields, value){for(let i=0;i<6;i++) await fields.nth(i).fill(value[i]);}
          await modal.locator('.btn-primary').click();
          await digits(modal.locator('input[maxlength="1"]'),otp(0));
          const bound=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/totp/enable');
          await modal.locator('button[type=submit]').click(); assert.equal((await bound).status(),200);
          await page.waitForURL(url=>url.pathname==='/login');
          await page.locator('#email').fill(email);await page.locator('#password').fill(password);
          await page.locator('button[type=submit]').click();
          const loginModal=page.locator('.components-auth-totp-login-modal__panel');await loginModal.waitFor();
          const verified=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/auth/login/2fa');
          await digits(loginModal.locator('input[maxlength="1"]'),otp(1));assert.equal((await verified).status(),200);
          await page.waitForURL(url=>url.pathname!=='/login');
          await page.goto(endpoint+'/profile');await page.locator('.components-user-profile-profile-totp-card__panel-2 .btn-outline-danger').click();
          const disabling=page.locator('.components-user-profile-totp-disable-dialog__panel');
          await disabling.locator('input[type=password]').fill(password);
          const unbound=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/user/totp/disable');
          await disabling.locator('button[type=submit]').click();assert.equal((await unbound).status(),200);
          await page.waitForURL(url=>url.pathname==='/login');
          console.log(`PASS: ${regular?'desktop user':'mobile admin'} Vue enrollment, 2FA login, enabled status, disable flow and reauthentication`);
        }
        if (guide) {
          await page.goto(endpoint+'/admin/usage-guide/settings');
          const editor=page.locator('.usage-guide-editor');
          const text=editor.locator('textarea');
          await page.waitForFunction(()=>document.querySelector('.usage-guide-editor textarea')?.value.startsWith('# 使用说明'));
          await text.fill('# Fixture guide\n\nLocally published from the original editor.');
          await editor.getByRole('switch').click();
          const updated=page.waitForResponse(r=>new URL(r.url()).pathname==='/api/v1/admin/settings' && r.request().method()==='PUT');
          await editor.locator('.btn-primary').click();
          assert.equal((await updated).status(),200);
          await page.goto(endpoint+'/usage-guide');
          await page.locator('.usage-guide-content').getByRole('heading',{name:'Fixture guide'}).waitFor();
          await page.goto(endpoint+'/admin/usage-guide/settings');
          await page.waitForFunction(()=>document.querySelector('.usage-guide-editor textarea')?.value.startsWith('# Fixture guide'));
          assert.equal(await editor.getByRole('switch').getAttribute('aria-checked'),'true');
          console.log('PASS: original settings editor, save, reader rendering and editor reload');
        }
      }
    }
    console.log(baseline?'PASS: original Vue setup rendered':'PASS: adapted Vue setup, confirmation, SQLite commit, login redirect');
  } finally {
    if(browser) await browser.close();
    server.kill('SIGTERM'); await done;
    await fs.rm(dir,{recursive:true,force:true});
  }
}
main().catch(error=>{console.error(error);process.exitCode=1});
