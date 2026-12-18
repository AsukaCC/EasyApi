// Drive only the unmodified user editor against a disposable loopback instance.
const assert = require('node:assert/strict');
const {chromium} = require('playwright');
const {base,user,token,owner,attribute,initial} = JSON.parse(require('node:fs').readFileSync(0,'utf8'));

async function main() {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  const path = `/api/v1/admin/users/${owner}/attributes`;
  let previous = initial;
  try { for (const width of [1280,390]) {
    const page = await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
    try {
      page.setDefaultTimeout(10000);
      await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      await page.goto(base+'/login');
      await page.evaluate(({user,token})=>{
        localStorage.setItem('auth_token',token);localStorage.setItem('auth_user',JSON.stringify(user));
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
      },{user,token});
      const response = (method,route)=>page.waitForResponse(r=>r.request().method()===method && new URL(r.url()).pathname===route);
      const [users] = await Promise.all([response('GET','/api/v1/admin/users'),page.goto(base+'/admin/users')]);
      const person = (await users.json()).data.items.find(u=>u.id===owner);assert(person);
      const edit = page.locator('.data-table__row, .data-table__mobile-card').filter({hasText:person.email}).locator('.views-admin-users-view__action-9');
      const field = page.locator('#edit-user-form .components-user-user-attribute-form__panel > div').filter({has:page.locator('label',{hasText:'Fixture region'})}).locator('input');
      const open = async expected=>{
        const [read] = await Promise.all([response('GET',path),edit.click()]);
        assert.equal(read.status(),200);
        assert.equal((await read.json()).data.find(r=>r.attribute_id===attribute)?.value,expected);
        await field.waitFor();
        await page.waitForFunction(({text,value})=>Array.from(document.querySelectorAll('#edit-user-form .components-user-user-attribute-form__panel > div')).some(group=>group.querySelector('label')?.textContent.includes(text)&&group.querySelector('input')?.value===value),{text:'Fixture region',value:expected});
      };
      await open(previous);
      previous = `region-${width}`;
      await field.fill(previous);
      const [saved] = await Promise.all([response('PUT',path),response('GET','/api/v1/admin/users'),page.locator('button[form="edit-user-form"]').click()]);
      assert.equal(saved.status(),200);
      assert.equal((await saved.json()).data.find(r=>r.attribute_id===attribute).value,previous);
      await field.waitFor({state:'hidden'});
      await open(previous);
      await page.getByRole('dialog').getByRole('button',{name:'取消',exact:true}).click();
      console.log(`PASS: original editor read, saved and reopened the attribute at ${width}px`);
    } finally { await page.close(); }
  }} finally { await browser.close(); }
}
main().catch(err=>{console.error(err.message);process.exitCode=1;});
