// Runs only on disposable fixtures. Standalone invocations receive both sessions via stdin.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base, adminToken, normalToken, admin, owner}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport: {width, height: 844}, locale: 'zh-CN', serviceWorkers: 'block'});
      let stage = 'login';
      page.setDefaultTimeout(6000);
      try {
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        await page.goto(base + '/login');
        await page.evaluate(({t,u}) => {
          localStorage.setItem('auth_token',t); localStorage.setItem('auth_user',JSON.stringify(u));
          localStorage.setItem(`admin_guide_${u.id}_admin_v4_interactive`,'true');
        }, {t:adminToken,u:admin});
        const wait = (method, path) => page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === '/api/v1/' + path, {timeout:12000}).catch(() => {
          throw Error(`No ${method} /api/v1/${path.replace(owner, ':id')} response`);
        });
        stage = 'load directory';
        const [res] = await Promise.all([wait('GET','admin/users'), page.goto(base + '/admin/users')]);
        const user = (await res.json()).data.items.find(x => x.id === owner);
        const row = page.locator('.data-table__row, .data-table__mobile-card').filter({hasText:user.email});
        const dialog = page.getByRole('dialog');
        const privateRow = dialog.locator('.components-admin-user-user-allowed-groups-modal__panel-9').filter({hasText:'reader-only'});
        const open = async checked => {
          stage = `open actions (grant=${checked})`;
          const more = row.locator('.action-menu-trigger');
          // The original menu dismisses on scroll. Finish revealing off-screen cards
          // before clicking, just as a reader would after scrolling the list.
          await more.scrollIntoViewIfNeeded();
          await more.click({trial:true});
          await more.click();
          stage = `select group menu (grant=${checked})`;
          const [catalog] = await Promise.all([wait('GET','admin/groups'),page.locator('.action-menu-content').getByRole('button',{name:'分组',exact:true}).click()]);
          stage = 'check dialog and catalog';
          assert.equal(catalog.status(),200);
          assert.equal(new URL(catalog.url()).searchParams.get('page_size'),'1000');
          const groups = (await catalog.json()).data.items;
          const target = groups.find(g => g.name === 'reader-only');
          await privateRow.waitFor();
          assert.equal(await privateRow.getByRole('checkbox').isChecked(),checked);
          const names = await dialog.locator('.components-admin-user-user-allowed-groups-modal__text-3').allTextContents();
          assert.deepEqual(names.slice().sort(),groups.filter(g => g.subscription_type === 'standard' && g.status === 'active').map(g => g.name).sort());
          const publicRow = dialog.locator('.components-admin-user-user-allowed-groups-modal__panel-18').filter({hasText:'migration-catalog'});
          assert.equal(await publicRow.locator('.components-admin-user-user-allowed-groups-modal__text-8').innerText(),'2.5x');
          return {target:target.id, exclusive:groups.filter(g => g.subscription_type === 'standard' && g.status === 'active' && g.is_exclusive)};
        };
        const visible = async (id,expected) => {
          const r = await page.request.get(base+'/api/v1/groups/available',{headers:{Authorization:'Bearer '+normalToken}});
          assert.equal(r.status(),200);
          assert.equal((await r.json()).data.some(g=>g.id===id),expected);
        };
        for (const next of [false,true]) {
          const {target:id, exclusive} = await open(!next);
          await visible(id,!next);
          stage = `toggle grant to ${next}`;
          await privateRow.locator('label').click();
          assert.equal(await privateRow.getByRole('checkbox').isChecked(),next);
          stage = `save grant=${next} and refresh directory`;
          const [put,list] = await Promise.all([wait('PUT','admin/users/'+owner),wait('GET','admin/users'),dialog.getByRole('button',{name:'保存',exact:true}).click()]);
          assert.equal(put.status(),200);
          const body = put.request().postDataJSON(); assert.deepEqual(Object.keys(body),['allowed_groups']);
          assert.deepEqual(body.allowed_groups,exclusive.filter(g=>g.id===id ? next : (user.allowed_groups??[]).includes(g.id)).map(g=>g.id));
          assert.deepEqual((await put.json()).data.allowed_groups,body.allowed_groups);
          const updated=(await list.json()).data.items.find(x=>x.id===owner);
          assert.deepEqual((updated.allowed_groups??[]).sort(),body.allowed_groups.slice().sort());
          assert.deepEqual(updated.group_rates,user.group_rates);
          await dialog.waitFor({state:'hidden'}); await visible(id,next);
        }
        await open(true); await dialog.getByRole('button',{name:'取消',exact:true}).click();
        console.log(`PASS: Vue grant save, revoke, reopen and owner visibility at ${width}px`);
      } catch (e) {
        // Never log session state, table contents or response bodies.
        const menu = await page.locator('.action-menu-content').isVisible();
        const dialog = await page.getByRole('dialog').isVisible();
        throw Error(`${width}px ${stage}; menu=${menu}, dialog=${dialog}: ${e.message}`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
}
module.exports = run;
if (require.main === module) run(JSON.parse(readFileSync(0, 'utf8'))).catch(e => {console.error(e.message);process.exitCode=1;});
