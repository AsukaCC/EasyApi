// SIGKILL between per-account transactions, then replay the same filtered edit.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { address, docker, request, site } = require('./local-proxy-site.cjs')

async function main() {
  const image = process.argv[2]
  assert.ok(image,'Pass the local EasyApi image to verify')
  const containers = []
  try {
    const current = await site(containers,image)
    const groups=[]
    for (const name of ['New second','New first','Existing']) groups.push((await current.call('admin/groups','POST',{name})).id)
    const prefix='Interrupted membership '
    const count=2000
    const data=Array.from({length:count},(_,i)=>({name:prefix+i,platform:'anthropic',type:'apikey',credentials:{api_key:randomUUID()}}))
    data.push({name:'Not selected',platform:'anthropic',type:'apikey',credentials:{api_key:randomUUID()}})
    const receipt=await current.call('admin/accounts/data','POST',{data:{accounts:data,proxies:[]},skip_default_group_bind:true})
    assert.equal(receipt.account_created,count+1)
    const root='/api/v1/admin/accounts'
    const path='admin/accounts/bulk-update'
    const initial=await current.call(path,'POST',{filters:{},group_ids:[groups[2]]})
    assert.equal(initial.success,count+1)
    const untouched=(await current.call('admin/accounts?search=Not%20selected','GET')).items[0].id
    const wanted=groups.slice(0,2)
    const body={filters:{search:prefix},group_ids:wanted}
    const partial= current.call(path,'POST',body).then(()=>true,()=>false)
    const reads=[]
    const deadline=performance.now()+30000
    let complete=0
    while (complete===0 && performance.now()<deadline) {
      const now=performance.now()
      complete=(await current.call('admin/accounts?group='+groups[0]+'&page_size=1','GET')).total
      reads.push(performance.now()-now)
    }
    assert.ok(complete>0 && complete<count)
    docker('kill','--signal=KILL',current.id)
    await partial
    docker('start',current.id)
    const base=await address(current.id)
    const token=(await request(base,'/api/v1/auth/login','POST',null,current.admin)).access_token
    const pages=async () => {
      const result=[]
      for (const page of [1,2]) {
        const response=await request(base,root+'?search=Interrupted%20membership&page_size=1000&page='+page,'GET',token)
        assert.equal(response.total,count)
        result.push(...response.items)
      }
      assert.equal(new Set(result.map(r=>r.id)).size,count)
      return result
    }
    let changed=0
    for (const row of await pages()) {
      if (row.group_ids.includes(groups[0])) {
        assert.deepEqual(row.group_ids,wanted)
        changed++
      } else assert.deepEqual(row.group_ids,[groups[2]])
    }
    assert.ok(changed>=complete && changed<count)
    const began=performance.now()
    const result=await request(base,root+'/bulk-update','POST',token,body)
    const seconds=(performance.now()-began)/1000
    assert.equal(result.success,count)
    assert.equal(result.failed,0)
    assert.equal(new Set(result.success_ids).size,count)
    assert.deepEqual(result.failed_ids,[])
    for (const row of await pages()) assert.deepEqual(row.group_ids,wanted)
    assert.deepEqual((await request(base,root+'/'+untouched,'GET',token)).group_ids,[groups[2]])
    console.log('PASS '+changed+' complete and '+(count-changed)+' original after SIGKILL; replay '+count+' in '+seconds.toFixed(3)+' s; '+reads.length+' concurrent list reads, max '+Math.max(...reads).toFixed(1)+' ms')
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
main().catch(err=>{console.error(err);process.exitCode=1})
