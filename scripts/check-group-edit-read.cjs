// Only isolated fixtures call this; editing is opt-in on a disposable subscription group.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

function waitCandidates(page, path, platform) {
  return page.waitForResponse(r => {
    const url = new URL(r.url());
    return r.request().method() === 'GET' && url.pathname === path && url.searchParams.get('platform') === platform;
  });
}

async function compareChoices(form, res, saved = [], enabled = false) {
  assert.equal(res.status(), 200);
  const {models} = (await res.json()).data;
  assert(models.length > 0);
  const ids = [...new Set([...saved, ...models])];
  if (!enabled) {
    await form.locator('.views-admin-groups-view__panel-26').filter({hasText: /自定义 .* 模型列表/}).getByRole('button').click();
  }
  const rows = form.locator('.views-admin-groups-view__panel-31');
  await rows.nth(ids.length - 1).waitFor();
  assert.deepEqual(await rows.locator('span').allTextContents().then(texts => texts.map(t => t.trim())), ids);
  const checked = await rows.locator('input').evaluateAll(inputs => inputs.map(e => e.checked));
  assert.deepEqual(checked, ids.map(id => !saved.length || saved.includes(id)));
  await rows.first().getByRole('checkbox').click();
  return models;
}

async function editPrice(form, group, width) {
  const profit=form.locator('.views-admin-groups-view__panel-44');
  const percentages=profit.locator('input');
  assert.equal(await percentages.first().inputValue(),'12.34');
  const mismatch=await percentages.evaluateAll(inputs => inputs.map(e=>e.validity.stepMismatch));
  const evidence=process.env.GROUP_PRICE_EVIDENCE;
  if (['before','after'].includes(evidence) && width===1280) {
    const fs=require('node:fs/promises'), path=require('node:path');
    const dir=path.join(__dirname,'../docs/evidence/group-prices');
    await fs.mkdir(dir,{recursive:true});
    for (const w of [1280,390]) {
      await form.page().setViewportSize({width:w,height:844});
      await profit.screenshot({path:path.join(dir,`${evidence}-${w}.png`),animations:'disabled'});
    }
    await form.page().setViewportSize({width,height:844});
  }
  if (mismatch.some(Boolean)) throw Error('profit percentage step mismatch');
  const section = form.locator('.views-admin-groups-view__panel-49');
  const card = section.locator('.components-admin-channel-pricing-entry-card__panel');
  const existing = group.model_pricing?.[0];
  if (existing) {
    await card.locator('.components-admin-channel-pricing-entry-card__panel-2').click();
  } else {
    await section.locator('button.btn-secondary').click();
  }
  const input = card.locator('.components-admin-channel-pricing-entry-card__panel-9 input').first();
  assert.equal(await input.inputValue(), !existing ? '' : width === 1280 ? '0.0123' : '0.025');
  await input.fill(width === 1280 ? '0.025' : '0.00125');
  if (!existing) {
    const model = card.locator('.components-admin-channel-pricing-entry-card__panel-7 input');
    await model.fill('fixture-model');
    await model.press('Enter');
  }
}

async function run({base, token, user, id, mappedModel, references = [], saveLimits = false, savePrices = false}) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({viewport: {width, height: 844}, locale: 'zh-CN', serviceWorkers: 'block'});
      let stage = 'open directory';
      try {
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        await page.goto(base + '/login');
        await page.evaluate(({token, user}) => {
          localStorage.setItem('auth_token', token);
          localStorage.setItem('auth_user', JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, {token, user});
        const path = '/api/v1/admin/groups';
        const [res] = await Promise.all([page.waitForResponse(r => new URL(r.url()).pathname === path && r.request().method() === 'GET'), page.goto(base + '/admin/groups')]);
        assert.equal(res.status(), 200);
        const group = (await res.json()).data.items.find(g => g.id === id);
        assert(group);
        stage = 'read detail by ID';
        const detail = await page.request.get(base + path + '/' + id, {headers: {Authorization: `Bearer ${token}`}});
        assert.equal(detail.status(), 200);
        assert.deepEqual((await detail.json()).data, group);
        stage = 'open edit form';
        let detailReads = 0, writes = 0;
        page.on('request', r => {
          const p = new URL(r.url()).pathname;
          if (p === path + '/' + id && r.method() === 'GET') detailReads++;
          if (p.startsWith(path) && r.method() !== 'GET') writes++;
        });
        stage = 'create form platform candidates';
        await page.locator('[data-tour="groups-create-btn"]').click();
        const create = page.locator('#create-group-form');
        // Opening the page already requests the default platform. A different tab identifies this request.
        const [createRes] = await Promise.all([waitCandidates(page, path + '/models-list-candidates', 'typesafe'),
          create.getByRole('tab', {name: 'TypeSafe / Jev'}).click()]);
        assert.deepEqual(await compareChoices(create, createRes), ['jev-latest']);
        await page.getByRole('dialog').getByRole('button', {name: '取消', exact: true}).click();
        await create.waitFor({state: 'hidden'});
        stage = 'open edit form';
        const row = width === 1280 ? page.locator(`tr[data-row-id="${id}"]`)
          : page.locator('.data-table__mobile-card').filter({has: page.getByText(group.name, {exact: true})});
        const [editRes, accountResponses] = await Promise.all([waitCandidates(page, path + '/' + id + '/models-list-candidates', group.platform),
          Promise.all(references.map(ref => page.waitForResponse(r => r.request().method() === 'GET' && new URL(r.url()).pathname === '/api/v1/admin/accounts/' + ref.id))),
          row.locator('button.views-admin-groups-view__action-2').click()]);
        const form = page.locator('#edit-group-form');
        const name = form.locator('[data-tour="edit-group-form-name"]');
        await form.waitFor();
        stage = 'compare form';
        assert.equal(await name.inputValue(), group.name);
        assert.equal(await form.locator('textarea').first().inputValue(), group.description);
        assert.equal(Number(await form.locator('[data-tour="group-form-multiplier"]').inputValue()), group.rate_multiplier);
        const platform = form.locator('[data-tour="group-form-platform"] [role="tab"][aria-selected="true"]');
        assert.equal(await platform.count(), 1);
        assert(await platform.isDisabled());
        if (references.length) {
          stage = 'compare account references';
          for (const [i, ref] of references.entries()) {
            assert.equal(accountResponses[i].status(), ref.name ? 200 : 404);
            const v = await accountResponses[i].json();
            if (ref.name) { assert.equal(v.data.id, ref.id); assert.equal(v.data.name, ref.name); }
            else assert.equal(v.reason, 'ACCOUNT_NOT_FOUND');
          }
          const manifest = group.platform === 'openai';
          const ids = manifest ? group.codex_models_manifest_config.account_ids : group.model_routing['fixture-*'];
          assert.deepEqual(ids, references.map(r => r.id));
          const tags = manifest ? form.getByTestId('codex-manifest-selected-tags').locator(':scope > span')
            : form.locator('.views-admin-groups-view__panel-74 .views-admin-groups-view__text-17');
          for (const [i, ref] of references.entries()) {
            const label = ref.name || '#' + ref.id;
            await tags.nth(i).getByText(label, {exact: true}).or(tags.nth(i).filter({hasText: label})).first().waitFor();
            assert.equal((await tags.nth(i).innerText()).trim(), label);
          }
          assert.equal(await tags.count(), references.length);
        }
        stage = 'compare saved choices and edit candidates';
        const saved = group.models_list_config.models || [];
        const editModels = await compareChoices(form, editRes, saved, group.models_list_config.enabled);
        assert.equal(editModels[0], group.platform === 'openai' ? 'gpt-5.6-sol' : 'claude-fable-5-2');
        if (mappedModel) {
          assert.equal(editModels.at(-1), mappedModel);
          assert(!editModels.includes('fixture-private-target'));
        }
        if (group.name === 'migration-catalog') {
          assert.deepEqual(saved, ['fixture-model']);
          assert(!editModels.includes('fixture-model'));
        }
        stage = 'cancel';
        await page.getByRole('dialog').getByRole('button', {name: '取消', exact: true}).click();
        await form.waitFor({state: 'hidden'});
        assert.equal(detailReads, 0);
        assert.equal(writes, 0);
        const after = await page.request.get(base + path + '/' + id, {headers: {Authorization: `Bearer ${token}`}});
        assert.equal(after.status(), 200);
        assert.deepEqual((await after.json()).data, group);
        console.log(`PASS: group detail, create/edit model candidates and selections, cancel without writes at ${width}px`);
        if (references.length) console.log(`PASS: ${group.platform} account references by UUID, missing labels retained, cancel unchanged at ${width}px`);
        if (saveLimits || savePrices) {
          stage = 'save group form';
          const open = async () => {
            await Promise.all([waitCandidates(page,path+'/'+id+'/models-list-candidates',group.platform),row.locator('button.views-admin-groups-view__action-2').click()]);
            await form.waitFor();
          };
          const daily=form.locator('.views-admin-groups-view__panel-24 input').first();
          const description=`subscription edit ${width}`;
          await open();
          if (saveLimits) {
            assert.equal(group.subscription_type,'subscription');
            if(width===390) assert.equal(await daily.inputValue(),'12.34');
            await daily.fill(width===1280?'12.34':'');
            await form.locator('textarea').first().fill(description);
          }
          if (savePrices) await editPrice(form, group, width);
          stage = 'submit full group form';
          const [write]=await Promise.all([page.waitForResponse(r=>new URL(r.url()).pathname===path+'/'+id && r.request().method()==='PUT'),page.locator('button[form="edit-group-form"]').click()]);
          const payload=write.request().postDataJSON();
          if (saveLimits) {
            assert.equal(payload.daily_limit_points,width===1280?12.34:null);
            assert.equal(payload.image_price_1k,-1);
          }
          assert(Object.hasOwn(payload,'model_pricing')&&Object.hasOwn(payload,'codex_models_manifest_config'));
          if(write.status()!==200) throw Error('group PUT '+write.status()+' '+(await write.json()).reason);
          await form.waitFor({state:'hidden'});
          const saved=(await write.json()).data;
          if (saveLimits) {
            assert.equal(saved.daily_limit_points,width===1280?12.34:0);
            assert.equal(saved.description,description);
          }
          if (savePrices) {
            assert.equal(payload.model_pricing[0].input_price,width===1280?2.5e-8:1.25e-9);
            assert.deepEqual(saved.model_pricing[0].models,['fixture-model']);
            assert.equal(saved.model_pricing[0].input_price,payload.model_pricing[0].input_price);
            assert.equal(saved.model_pricing[0].platform,group.platform);
            assert.deepEqual(saved.model_pricing[0].reasoning_effort_multipliers,group.model_pricing?.[0]?.reasoning_effort_multipliers ?? null);
            assert.equal(saved.profit_min_margin,group.profit_min_margin);
            assert.equal(saved.profit_safety_buffer,group.profit_safety_buffer);
          }
          const [fresh]=await Promise.all([page.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()==='GET'),page.reload()]);
          assert.deepEqual((await fresh.json()).data.items.find(g=>g.id===id),saved);
          await open();
          if (saveLimits) {
            assert.equal(await daily.inputValue(),width===1280?'12.34':'0');assert.equal(await form.locator('textarea').first().inputValue(),description);
            console.log(`PASS: original subscription form PUT, quota and price sentinels, refresh and reopen at ${width}px`);
          }
          if (savePrices) {
            const card = form.locator('.components-admin-channel-pricing-entry-card__panel');
            await card.locator('.components-admin-channel-pricing-entry-card__panel-2').click();
            assert.equal(await card.locator('.components-admin-channel-pricing-entry-card__panel-9 input').first().inputValue(),width===1280?'0.025':'0.00125');
            console.log(`PASS: original model price editor, MTok conversion, full PUT and reopened price at ${width}px`);
          }
        }
      } catch (err) {
        const line = err.stack?.match(/check-group-edit-read\.cjs:(\d+):\d+/)?.[1] || 'unknown';
        const detail=err.message?.startsWith('group PUT ') || err.message==='profit percentage step mismatch' ? ': '+err.message : '';
        throw Error(`${width}px ${stage} on script line ${line} (${err.name}${detail})`);
      }
      finally { await page.close(); }
    }
  } finally { await browser.close(); }
}

run(JSON.parse(readFileSync(0, 'utf8'))).catch(err => {console.error(err.message); process.exitCode = 1;});
