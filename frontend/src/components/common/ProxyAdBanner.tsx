import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import './ProxyAdBanner.css'

import * as ui from '@/ui/view'

export default ui.view('ProxyAdBanner', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const $ = ui.bindings({ t })
  return () => (
    <a
      {...ui.dom({
        'data-s-7b849689c': '',
        className: 'proxy-ad-banner',
        href: 'https://sub2api.io/proxyip',
        target: '_blank',
        rel: 'noopener noreferrer',
      })}
    >
      {
        <span data-s-7b849689c="" className="proxy-ad-banner__label">
          {ui.text($.t('admin.proxies.ad.inline'))}
        </span>
      }
      {<Icon {...ui.props({ 'data-s-7b849689c': '', name: 'externalLink', size: 'xs' })} />}
    </a>
  )
})
