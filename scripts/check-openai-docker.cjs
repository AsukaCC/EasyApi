// Run the OpenAI regression checks on disposable installations only. No user volumes.
// node scripts/check-openai-docker.cjs CURRENT_IMAGE PREVIOUS_0460_IMAGE
const { spawnSync } = require('node:child_process')
const { mkdirSync } = require('node:fs')
const { join, resolve } = require('node:path')
const { site, docker } = require('./local-proxy-site.cjs')
const root = resolve(__dirname, '..')
const [current, previous] = process.argv.slice(2)

function check(name, expected, args, input) {
  // Child failures may contain response data. Report only the failed script and exit code.
  const result = spawnSync(process.execPath, [join(__dirname, `check-${name}.cjs`), ...args], {
    cwd: root, input, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe']
  })
  if (result.status !== 0) throw new Error(`${name} exited ${result.status ?? result.signal ?? 'without status'}`)
  const lines = result.stdout.split('\n').filter(line => /^PASS\b/.test(line))
  if (name === 'retired-routes-docker') {
    if (!result.stdout.includes(`Checked retired operations ${expected} / ${expected}`) || !lines.length) {
      throw new Error('retired routes or OpenAI control incomplete')
    }
    console.log(`PASS retired routes ${expected}/${expected} and OpenAI control`)
    return
  }
  if (lines.length !== expected) throw new Error(`${name} reported ${lines.length} of ${expected} checks`)
  console.log(`PASS ${name} (${lines.length})`)
}

async function main() {
  if (!current || !previous || current === previous || process.argv.length !== 4) {
    throw new Error('Expected current image and a distinct 0460 image')
  }
  require.resolve('playwright')
  mkdirSync(join(root, '.cache'), { recursive: true })
  // Freeze both local images before starting. Never pull a new tag halfway through a run.
  const imageId = image => docker('image', 'inspect', '--format', '{{.Id}}', image)
  const target = imageId(current)
  const baseline = imageId(previous)
  if (target === baseline) throw new Error('Both tags reference the same image')
  console.log(`Testing ${target} with upgrade from ${baseline}`)
  check('retired-routes-docker', 107, [target])
  check('openai-groups', 7, [target, baseline])
  for (const [name, count] of [
    ['openai-settings', 6], ['openai-account-editor', 4], ['openai-key-export', 4],
    ['openai-failover', 7], ['openai-archive-usage', 3], ['openai-backup-formats', 4],
    ['openai-bulk', 3], ['openai-import-replay', 4], ['openai-oauth-boundary', 3],
    ['openai-terms', 3], ['backup-cutover', 3], ['openai-live-admission', 5]
  ]) check(name, count, [target])
  const containers = []
  try {
    const { base, auth } = await site(containers, target)
    check('group-live', 2, [], JSON.stringify({ base, user: auth.user, token: auth.access_token }))
  } finally {
    for (const id of containers.reverse()) docker('rm', '-fv', id)
  }
}
main().catch(error => {
  console.error('FAIL', error.message.split('\n')[0])
  process.exitCode = 1
})
