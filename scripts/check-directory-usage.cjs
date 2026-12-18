// The Vue app reads real list and batch endpoints on this disposable loopback installation.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { chromium } = require('playwright');
const { base, user, token } = JSON.parse(readFileSync(0, 'utf8'));
const labels = ['用量', '用量 (Claude)', '用量 (OpenAI)'];
const table = '/api/v1/admin/users', batch = '/api/v1/admin/dashboard/users-usage';
const number = u => u.id === user.id ? 0 : Number(/^usage-(\d+)@example\.test$/.exec(u.email)[1]);

async function run() {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
      try {
        page.setDefaultTimeout(10000);
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        const wait = path => page.waitForResponse(r => new URL(r.url()).pathname === path);
        let requests = 0;
        page.on('request', r => { if (new URL(r.url()).pathname === batch) requests++; });
        const visit = () => page.goto(base + '/admin/users');
        const getPage = async (action, sort, order, n) => {
          const [list, stats] = await Promise.all([wait(table), wait(batch), action()]);
          assert.equal(list.status(), 200); assert.equal(stats.status(), 200);
          const params = new URL(list.url()).searchParams;
          if (sort) { assert.equal(params.get('sort_by'), sort); assert.equal(params.get('sort_order'), order); }
          const data = (await list.json()).data;
          assert.equal(data.page, n); assert.equal(data.total, 24);
          assert.deepEqual(stats.request().postDataJSON().user_ids, data.items.map(u => u.id));
          await checkRows(data.items, (await stats.json()).data.stats);
          return data.items.map(number);
        };
        const checkRows = async (items, stats) => {
          const mobile = page.viewportSize().width === 390;
          const rows = page.locator(mobile ? '.data-table__mobile-card' : 'tr[data-row-id]');
          for (const [index, u] of items.entries()) {
            const i = number(u), claude = i ? 2*(24-i) : 0;
            const row = rows.nth(index);
            await row.getByText(u.email, { exact: true }).waitFor({state:'attached'});
            assert.equal(stats[u.id].today_actual_cost, i); assert.equal(stats[u.id].total_actual_cost, i+claude);
            const units = '.components-user-platform-usage-breakdown__text-2';
            for(const [j, cost] of [i, i+claude].entries()) {
              await row.locator(units).nth(j).filter({ hasText: new RegExp(`^${cost}\\.00 积分$`) }).waitFor({state:'attached'});
            }
            if (i) {
              assert.deepEqual(await row.locator('.components-user-platform-cost-cell__text-2').allTextContents(),
                [0,claude,i,i].map(x=>`${x}.00 积分`));
            } else { assert.equal(await row.locator('.components-user-platform-cost-cell__text-3').count(), 2); }
          }
        };
        await page.goto(base+'/login');
        await page.evaluate(({user,token}) => {
          localStorage.setItem('auth_token',token); localStorage.setItem('auth_user',JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, {user,token});
        const [initial] = await Promise.all([wait(table),visit()]);
        const first = (await initial.json()).data;
        assert.equal(first.total,24); assert(first.page_size < first.total);
        await page.getByText(first.items[0].email,{exact:true}).first().waitFor();
        assert.equal(requests, 0);
        const menu = page.getByTitle('列设置',{exact:true});
        await menu.click();
        let stats;
        for (const [i, label] of labels.entries()) {
          const [reply] = await Promise.all([wait(batch),page.locator('.filter-toolbar').getByRole('button',{name:label,exact:true}).click()]);
          assert.equal(reply.status(),200); assert(['hit','miss'].includes(reply.headers()['x-snapshot-cache']));
          if (i===1) assert.equal(reply.headers()['x-snapshot-cache'],'hit');
          stats=(await reply.json()).data.stats;
        }
        await menu.click();
        await checkRows(first.items,stats);
        const next = () => page.locator('.components-common-pagination__panel').getByRole('button',{name:'下一页',exact:true}).click();
        if(width === 390) {
          assert.equal(await page.locator('[data-test^="usage-sort-trigger-"]').count(),0);
          const second=await getPage(next,null,null,2);
          assert(!second.some(i=>first.items.map(number).includes(i)));
        } else {
          const sort = async (column, metric, order) => {
            await page.locator(`[data-test="usage-sort-trigger-${column}"]`).click();
            return getPage(()=>page.locator(`[data-test="usage-sort-${column}-${metric}"]`).click(), column+'_'+metric,order,1);
          };
          assert.equal((await sort('usage','total','desc'))[0],1);
          assert.equal((await sort('usage_anthropic','total','desc'))[0],1);
          assert.equal((await sort('usage_openai','today','desc'))[0],23);
          const second=await getPage(next,'usage_openai_today','desc',2);
          assert.equal(second[0],23-first.page_size); assert.equal(second.at(-1),0);
          assert.equal((await sort('usage_openai','today','asc'))[0],0);
          await page.setViewportSize({width:390,height:844});
          assert.equal((await getPage(visit,'usage_openai_today','asc',1))[0],0);
        }
        console.log(`PASS: ${width}px original directory columns, amounts and pagination`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
}
run().catch(e => { console.error(e.message); process.exitCode=1; });
