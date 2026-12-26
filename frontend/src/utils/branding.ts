import { sanitizeUrl } from '@/utils/url'

export const DEFAULT_SITE_LOGO = '/logo.svg'

export function siteLogoUrl(logoUrl?: string): string {
  return sanitizeUrl(logoUrl || '', { allowRelative: true, allowDataUrl: true }) || DEFAULT_SITE_LOGO
}

export function updateFavicon(logoUrl: string): void {
  const url = siteLogoUrl(logoUrl)
  let link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
  if (!link) {
    link = document.createElement('link')
    link.rel = 'icon'
    document.head.appendChild(link)
  }

  // Let the browser infer the type of custom icons such as PNG and WebP.
  if (url === DEFAULT_SITE_LOGO) link.type = 'image/svg+xml'
  else link.removeAttribute('type')
  if (link.getAttribute('href') !== url) link.href = url
}
