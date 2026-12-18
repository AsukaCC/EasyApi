const assert = require('node:assert/strict')
const { docker, address, request, site, start } = require('./local-proxy-site.cjs')

async function main() {
  const [previous, current, mode] = process.argv.slice(2)
  const containers = []
  const restored = docker('volume','create')
  try {
    const source = await site(containers,previous)
    const group = await source.call('admin/groups','POST',{name:'Archive fixture',platform:'anthropic',rate_multiplier:1})
    const key = await source.call('keys','POST',{name:'Existing project',group_id:group.id})
    docker('exec',source.id,'easyapi','backup','/data/before.sqlite')
    const volume = docker('inspect','--format','{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}',source.id)
    docker('stop',source.id)
    async function verify(id) {
      const base = await address(id)
      const auth = await request(base,'/api/v1/auth/login','POST',null,source.admin)
      const row = await request(base,'/api/v1/keys/'+key.id,'GET',auth.access_token)
      assert.equal(row.group_id,group.id)
      assert.deepEqual(row.group_ids,[group.id])
      assert.ok(row.key === key.key)
      return {base,token:auth.access_token}
    }
    const upgraded = start(containers,current,['--volume',volume+':/data'])
    let {base,token} = await verify(upgraded)
    if (mode === '--email-blacklist') {
      const route='/api/v1/admin/settings/registration-email-blacklist'
      const old=await request(base,route,'GET',token)
      assert.deepEqual(old.emails,[])
      await request(base,route,'PUT',token,{emails:['retained@example.test']})
      docker('restart',upgraded)
      ;({base,token}=await verify(upgraded))
      assert.deepEqual((await request(base,route,'GET',token)).emails,['retained@example.test'])
      console.log('PASS blacklist starts empty on upgrade and saved entries survive restart')
    }
    await request(base,'/api/v1/admin/api-keys/'+key.id,'PUT',token,{group_ids:[]})
    const cleared = await request(base,'/api/v1/keys/'+key.id,'GET',token)
    assert.equal(cleared.group_ids,null)
    const signing = 'EASYAPI_SIGNING_KEY_FILE=/data/signing-key'
    docker('run','--rm','--network','none','--read-only','--volume',volume+':/source:ro','--volume',restored+':/data','-e',signing,'--entrypoint','/bin/sh',previous,'-ec',
      'cp -p /source/easyapi.sqlite.session-key /data/signing-key\nexec easyapi restore /source/before.sqlite /data/restored')
    await verify(start(containers,previous,['--volume',restored+':/data','-e',signing,'-e','EASYAPI_DATA_DIR=/data/restored']))
    console.log('PASS previous key and primary group survived upgrade and pre-upgrade snapshot rollback')
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
    docker('volume','rm',restored)
  }
}
main().catch(error=>{console.error(error.message);process.exitCode=1})
