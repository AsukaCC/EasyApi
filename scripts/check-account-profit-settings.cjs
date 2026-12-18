const assert = require('node:assert/strict')
const {createHash, randomUUID} = require('node:crypto')
const {readFileSync} = require('node:fs')
const {join} = require('node:path')
const {address, docker, request, site, start} = require('./local-proxy-site.cjs')

async function run() {
  const [previous, candidate] = process.argv.slice(2)
  assert.ok(previous && candidate, 'provide the 0089 and candidate image tags')
  const containers = []
  const volume = docker('volume', 'create', 'easyapi-profit-' + randomUUID())
  const mount = ['--volume', volume + ':/data']
  const query = sql => docker('run','--rm','--network','none','--user','10001:10001',
    '--volume',volume + ':/data:ro','node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
    "const db=new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite',{readOnly:true});console.log(db.prepare(process.argv[1]).get().value)",sql)
  try {
    const old = await site(containers, previous, mount)
    const imported = await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts:[
      {name:'profit sample',platform:'openai',type:'oauth',credentials:{access_token:randomUUID()}}
    ]}})
    assert.equal(imported.account_created,1)
    const [account] = (await old.call('admin/accounts','GET')).items
    docker('stop',old.id)
    assert.equal(query('SELECT max(version) AS value FROM _sqlx_migrations WHERE success'), '89')
    const id = start(containers,candidate,mount)
    let base = await address(id)
    const path = '/api/v1/admin/accounts/' + account.id + '/profit-settings'
    const put = body => request(base,path,'PUT',old.auth.access_token,body)
    const saved = await put({subscription_cost_points:25.5})
    assert.equal(saved.subscription_cost_points,25.5)
    assert.ok(Number.isFinite(Date.parse(saved.updated_at)))
    docker('restart',id)
    base = await address(id)
    assert.equal((await request(base,'/api/v1/admin/accounts/' + account.id,'GET',old.auth.access_token)).name,account.name)
    const migration = readFileSync(join(__dirname, '../migrations/0090_account_profit_settings.sql'))
    assert.equal(query('SELECT lower(hex(checksum)) AS value FROM _sqlx_migrations WHERE version=90 AND success'),
      createHash('sha384').update(migration).digest('hex'))
    assert.equal(query('SELECT cost_e10 AS value FROM account_profit_settings'),'255000000000')
    assert.deepEqual(await put({subscription_cost_points:null}),{})
    assert.equal(query('SELECT count(*) AS value FROM account_profit_settings'),'0')
    console.log('Passed 0089 upgrade, subscription cost save, durable restart and clear')
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
    docker('volume','rm',volume)
  }
}
run().catch(err => {console.error(err.message);process.exitCode=1})
