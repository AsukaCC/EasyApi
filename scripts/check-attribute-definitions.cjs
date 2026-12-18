// Run only on a disposable loopback installation. Existing (optional) is a PG fixture.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { base, token, user, owner, existing } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
const resource = '/api/v1/admin/user-attributes';
const values = `/api/v1/admin/users/${owner}/attributes`;

async function main() {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  const deleted = [];
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
      try {
        page.setDefaultTimeout(10000);
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        const response = (method, path) => page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === path);
        const api = async (path, method='GET', body) => {
          const reply = await page.request.fetch(base+path, { method, headers: { authorization: `Bearer ${token}` }, data: body });
          assert.equal(reply.status(), 200); return (await reply.json()).data;
        };
        await page.goto(base+'/login');
        await page.evaluate(({ user, token }) => {
          localStorage.setItem('auth_token', token); localStorage.setItem('auth_user', JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, { user, token });
        await Promise.all([response('GET','/api/v1/admin/users'),page.goto(base+'/admin/users')]);
        const config = page.getByTitle('属性配置', {exact:true});
        const open = () => Promise.all([response('GET',resource), config.click()]);
        await open();
        const form=page.locator('#attribute-form');
        const keyField=form.locator('input[pattern]');
        const nameField=form.locator('input[required]:not([pattern])').first();
        const submit=page.locator('button[form="attribute-form"]');
        const legacy = width === 390 && existing;
        const key = legacy ? existing.key : `browser_attr_${width}`;
        let id;
        if (!legacy) {
          await page.getByRole('button',{name:'添加属性',exact:true}).click();
          await keyField.fill(key); await nameField.fill('Browser attribute');
          const [reply] = await Promise.all([response('POST',resource),response('GET',resource),submit.click()]);
          assert.equal(reply.status(),200); id=(await reply.json()).data.id;
          await api(values,'PUT',{ values:{[id]:`value-${width}`} });
        } else { id=existing.id; }
        const row=page.locator('.components-user-user-attributes-config-modal__panel-6').filter({has:page.getByText(key,{exact:true})});
        await row.getByTitle('编辑').click();
        assert(await keyField.isDisabled()); assert.equal(await keyField.inputValue(),key);
        const changed=`Attribute at ${width}`;
        await nameField.fill(changed);
        const [saved]=await Promise.all([response('PUT',`${resource}/${id}`),response('GET',resource),submit.click()]);
        assert.equal(saved.status(),200); assert.equal((await saved.json()).data.id,id);
        await row.getByText(changed,{exact:true}).waitFor();
        await page.getByRole('button',{name:'关闭',exact:true}).last().click();
        await open(); await row.getByText(changed,{exact:true}).waitFor();
        const before=await api(values);
        assert(before.some(v=>v.attribute_id===id && v.value===(legacy?existing.value:`value-${width}`)));
        await row.getByTitle('删除').click(); await page.locator('.confirm-dialog__button--cancel').click();
        assert.deepEqual(await api(values),before);
        await row.getByTitle('删除').click();
        const [removed]=await Promise.all([response('DELETE',`${resource}/${id}`),response('GET',resource),page.locator('.confirm-dialog__button--danger').click()]);
        assert.equal(removed.status(),200); await row.waitFor({state:'detached'});
        assert.deepEqual(await api(values),before.filter(v=>v.attribute_id!==id));
        deleted.push(id);
        console.error(`PASS: original configuration form, edit/reopen, cancel and confirmed deletion at ${width}px`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
  console.log(JSON.stringify(deleted));
}
main().catch(err=>{console.error(err.message);process.exitCode=1;});
