const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { chromium } = require('playwright');

async function verify({ base, user, token, id, trade, enabled, member }) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const width of [1280, 390]) {
      if (member) {
        const memberPage=await browser.newPage({ viewport:{width,height:844}, serviceWorkers:'block' });
        try {
          await memberPage.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
          await memberPage.goto(base+'/login');
          await memberPage.evaluate(({user,token})=>{
            localStorage.setItem('auth_token',token); localStorage.setItem('auth_user',JSON.stringify(user));
          },member);
          await memberPage.goto(base+'/orders');
          await memberPage.waitForURL(u=>u.pathname==='/feature-unavailable' && u.searchParams.get('feature')==='payment');
          console.log(`PASS: ${width}px ordinary user order route honored the separate visibility flag`);
        } finally { await memberPage.close(); }
      }
      const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
      page.setDefaultTimeout(10000);
      try {
        let writes = 0;
        await page.route('**/*', r => {
          const url = new URL(r.request().url());
          if (url.origin !== base) return r.abort();
          if (url.pathname.startsWith('/api/v1/admin/payment/') && r.request().method() !== 'GET') { writes++; return r.abort(); }
          return r.continue();
        });
        await page.goto(base + '/login');
        await page.evaluate(({ user, token }) => {
          localStorage.setItem('auth_token', token); localStorage.setItem('auth_user', JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, { user, token });
        assert.equal(await page.evaluate(() => localStorage.getItem('payment_enabled_cached')), null);
        const path = '/api/v1/admin/payment/orders';
        const load = async (target, act, keyword) => {
          const [r] = await Promise.all([page.waitForResponse(r => {
            const u = new URL(r.url()); return u.pathname === target && (!keyword || u.searchParams.get('keyword') === keyword);
          }), act()]);
          assert.equal(r.status(), 200); return (await r.json()).data;
        };
        const [settings,config,orders]=await Promise.all([
          ...['/api/v1/admin/settings','/api/v1/admin/payment/config'].map(target => page.waitForResponse(r=>new URL(r.url()).pathname===target)),
          enabled ? page.waitForResponse(r=>new URL(r.url()).pathname===path) : Promise.resolve(null),
          page.goto(base + '/admin/orders'),
        ]);
        assert.equal(settings.status(),200); assert.equal(config.status(),200);
        assert.equal((await settings.json()).data.payment_enabled,enabled);
        assert.equal((await config.json()).data.enabled,enabled);
        await page.waitForURL(base + (enabled ? '/admin/orders' : '/admin/settings/features'));
        if (enabled) {
          assert.equal(orders.status(),200); assert.equal((await orders.json()).data.total,2);
          await page.goto(base + '/admin/users'); // enter via the actual orders menu from another page
        }
        const toggle=page.locator('button[aria-controls="admin-sidebar"]:visible');
        if (width < 1024) {
          await toggle.waitFor();
          if (await toggle.getAttribute('aria-expanded')==='false') await toggle.click();
          await page.locator('button[aria-controls="admin-sidebar"][aria-expanded="true"]').waitFor();
        }
        const nav=page.locator('#admin-sidebar');
        const parent=nav.locator('button[aria-expanded]').filter({hasText:/订单管理|Order Management|Orders/i}).first();
        if (await parent.getAttribute('aria-expanded')==='false') await parent.click();
        await nav.locator('a[href="/admin/orders/settings"]').waitFor();
        const link=nav.locator('a[href="/admin/orders"]');
        if (!enabled) {
          assert.equal(await link.count(),0); assert.equal(writes,0);
          console.log(`PASS: ${width}px cold disabled order route redirected, payment settings retained, order link hidden`);
          continue;
        }
        assert.equal((await load(path, () => link.click())).total,2);
        const filter = trade.toLowerCase();
        const selected = await load(path, () => page.locator('.views-admin-orders-admin-orders-view__panel-4 input').fill(filter), filter);
        assert.deepEqual(selected.items.map(r => r.id), [id]);
        const detail = await load(path + '/' + id, () => page.locator('.views-admin-orders-admin-orders-view__action:visible').click());
        assert.deepEqual(detail.auditLogs.map(r => r.action), ['FIRST', 'SECOND']);
        const dialog = page.getByRole('dialog');
        await dialog.getByText(trade, { exact: true }).waitFor();
        await dialog.getByText('fixture-order-envelope-audit', { exact: true }).waitFor();
        await page.keyboard.press('Escape'); await dialog.waitFor({ state: 'hidden' });
        assert.equal(writes, 0);
        console.log(`PASS: ${width}px cold enabled order route and sidebar; original search, detail and two audit events over real GETs`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
}
verify(JSON.parse(readFileSync(0, 'utf8'))).catch(e => { console.error(e.message); process.exitCode = 1; });
