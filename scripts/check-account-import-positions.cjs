const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {address, docker, request, site} = require('./local-proxy-site.cjs')

async function run() {
  const [image] = process.argv.slice(2)
  assert.ok(image, 'provide the candidate image tag')
  const containers = []
  try {
    const server = await site(containers, image)
    const dataPath = '/api/v1/admin/accounts/data'
    const makeAccount = () => ({
      name:'Selection twin', platform:'openai', type:'oauth',
      credentials:{access_token:randomUUID()}
    })
    const first = makeAccount()
    const third = makeAccount()
    first.priority = 3
    third.priority = 17
    const pack = {data:{proxies:[],accounts:[first,{...first,credentials:{}},third]}}
    const send = (base,body) => request(base,dataPath,'POST',server.auth.access_token,body)
    const receipt = await send(server.base,pack)
    assert.equal(receipt.account_created,2)
    assert.equal(receipt.account_failed,1)
    assert.deepEqual(receipt.errors.map(e=>[e.kind,e.name]),[['account','#2']])
    const rows = () => JSON.parse(docker('run','--rm','--network','none','--user','10001:10001',
      '--volumes-from',server.id+':ro','node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "const db=new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite',{readOnly:true});console.log(JSON.stringify(db.prepare('SELECT account_id,batch_id,row_index FROM upstream_account_data ORDER BY batch_id,row_index').all()))"))
    const original = rows()
    assert.deepEqual(original.map(r=>r.row_index),[0,2])
    assert.equal(new Set(original.map(r=>r.batch_id)).size,1)
    assert.equal(new Set(original.map(r=>r.account_id)).size,2)
    // Read the two target accounts through the normal administrator API.
    for (const {account_id,row_index} of original) {
      const row = await server.call('admin/accounts/'+account_id,'GET')
      assert.equal(row.priority, pack.data.accounts[row_index].priority)
    }
    docker('restart',server.id)
    const base = await address(server.id)
    assert.deepEqual(await send(base,pack),receipt)
    assert.deepEqual(rows(),original)
    const another = await send(base,{data:{proxies:[],accounts:[makeAccount()]}})
    assert.equal(another.account_created,1)
    const all = rows()
    assert.equal(all.length,3)
    assert.deepEqual(all.filter(r=>r.batch_id===original[0].batch_id),original)
    assert.equal(all.filter(r=>r.row_index===0).length,2)
    console.log('Passed same-name partial import, original input positions, replay after restart, and separate batch identity')
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
run().catch(err=>{console.error(err.message);process.exitCode=1})
