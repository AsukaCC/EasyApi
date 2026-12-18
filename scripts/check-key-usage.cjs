// Credentials are synthetic and arrive through stdin only. Do not echo browser request data.
const { chromium } = require('playwright');
const { readFileSync } = require('node:fs');
const assert = require('node:assert/strict');
async function run() {
  const {base,key}=JSON.parse(readFileSync(0,'utf8'));
  assert(/^http:\/\/127\.0\.0\.1:\d+$/.test(base));
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,390]) {
      const page=await browser.newPage({viewport:{width,height:844},locale:'zh-CN',serviceWorkers:'block'});
      await page.route('**/*',r=>new URL(r.request().url()).origin===base?r.continue():r.abort());
      await page.goto(base+'/key-usage');
      const field=page.locator('.views-key-usage-view__field').first();
      await field.fill(key);
      const reply=page.waitForResponse(r=>new URL(r.url()).pathname==='/v1/usage');
      await field.press('Enter');
      const res=await reply;assert.equal(res.status(),200);assert(!res.url().includes(key));
      assert.equal((await res.json()).quota.remaining,3.25);
      await page.getByText(/3\.25/).first().waitFor();
      await page.close();
    }
    console.log('PASS: original desktop and mobile /key-usage queried and displayed the real quota');
  } finally {await browser.close();}
}
run().catch(e=>{console.error('Public key usage check failed:',e.name);process.exitCode=1;});
