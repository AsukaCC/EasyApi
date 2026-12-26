// @vitest-environment node
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import config from '../../../../vite.config'

const frontendRoot = resolve(__dirname, '../../../..')
const stripeConsumers = [
  'src/views/user/StripePaymentView.tsx',
  'src/views/user/StripePopupView.tsx',
]

function readFrontendFile(path: string): string {
  return readFileSync(resolve(frontendRoot, path), 'utf8')
}

describe('Stripe lazy-loading contract', () => {
  it.each(stripeConsumers)('%s uses the side-effect-free Stripe loader', (path) => {
    const source = readFrontendFile(path)

    expect(source).toContain("await import('@stripe/stripe-js/pure')")
    expect(source).not.toMatch(/await import\(['"]@stripe\/stripe-js['"]\)/)
  })

  it('keeps Stripe out of the shared vendor chunk', async () => {
    if (typeof config !== 'function') throw new Error('Expected a Vite configuration factory')
    const resolved = await config({ command: 'build', mode: 'production' })
    const output = resolved.build?.rollupOptions?.output
    const chunks = Array.isArray(output) ? output[0].manualChunks : output?.manualChunks
    if (typeof chunks !== 'function') throw new Error('Missing chunk selection function')
    const classify = (id: string) => chunks('/app/node_modules/' + id, {
      getModuleIds: () => new Set<string>().values(),
      getModuleInfo: () => null,
    })
    expect(classify('@stripe/stripe-js/dist/pure.mjs')).toBe('vendor-stripe')
    expect(classify('react/index.js')).toBe('vendor-react')
    expect(classify('another-library/index.js')).not.toBe('vendor-stripe')
  })
})
