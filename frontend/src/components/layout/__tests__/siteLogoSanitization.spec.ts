import { cleanup, render } from '@testing-library/react'
import { createElement } from 'react'
import { afterEach, describe, expect, it } from 'vitest'
import SiteLogo from '@/components/common/SiteLogo'
import { updateFavicon } from '@/utils/branding'

afterEach(() => {
  cleanup()
  document.head.querySelector('link[rel="icon"]')?.remove()
})

describe('site_logo sanitization', () => {
  it.each([
    ['', '/logo.svg'],
    ['javascript:alert(1)', '/logo.svg'],
    ['//example.invalid/untrusted.png', '/logo.svg'],
    ['data:text/html,wrong-type', '/logo.svg'],
    ['/brand.svg', '/brand.svg'],
    [' https://example.invalid/brand.webp ', 'https://example.invalid/brand.webp'],
    ['data:image/png;base64,AA==', 'data:image/png;base64,AA=='],
  ])('uses the same safe source for the logo and the favicon with %s', (src, expected) => {
    const { container } = render(createElement(SiteLogo, { src, className: 'size-8' }))
    updateFavicon(src)
    expect(container.querySelector('img')?.getAttribute('src')).toBe(expected)
    expect(document.head.querySelector('link[rel="icon"]')?.getAttribute('href')).toBe(expected)
  })
})
