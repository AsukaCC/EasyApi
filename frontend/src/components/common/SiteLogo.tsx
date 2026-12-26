import { DEFAULT_SITE_LOGO, siteLogoUrl } from '@/utils/branding'

interface SiteLogoProps {
  src?: string
  alt?: string
  className: string
  customClassName?: string
}

export default function SiteLogo({ src, alt = '', className, customClassName = 'rounded-lg' }: SiteLogoProps) {
  const url = siteLogoUrl(src)
  // The transparent mark extends into the corners. Only frame uploaded artwork.
  const frame = url === DEFAULT_SITE_LOGO ? '' : customClassName
  return <img src={url} alt={alt} className={`shrink-0 object-contain ${className} ${frame}`} />
}
