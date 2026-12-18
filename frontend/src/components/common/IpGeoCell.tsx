import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { fetchOne, getEntry } from '@/utils/ipGeoLookup'

import * as ui from '@/ui/view'

export default ui.view('IpGeoCell', ['ip'], [], [], (ctx) => {
  const props = ctx.inputs<{ ip: string }>()
  const { t } = useI18n()

  const entry = computed(() => getEntry(props.ip))

  const tooltipText = computed(() => {
    const detail = entry.value.detail
    if (!detail) return ''
    const lines = [
      detail.organization ? `${t('usage.ipGeo.detailOrg')}: ${detail.organization}` : '',
      detail.timezone ? `${t('usage.ipGeo.detailTimezone')}: ${detail.timezone}` : '',
      detail.accuracy != null ? `${t('usage.ipGeo.detailAccuracy')}: ${detail.accuracy}km` : '',
      detail.latitude && detail.longitude
        ? `${t('usage.ipGeo.detailCoordinates')}: ${detail.latitude}, ${detail.longitude}`
        : '',
    ].filter(Boolean)
    return lines.join('\n')
  })

  const handleFetch = () => {
    void fetchOne(props.ip)
  }

  const handleRefresh = () => {
    void fetchOne(props.ip, true)
  }

  const handleOpenDetail = () => {
    window.open(
      `https://www.iplocation.net/ip-lookup?query=${encodeURIComponent(props.ip)}`,
      '_blank',
      'noopener,noreferrer',
    )
  }

  const $ = ui.bindings({ handleFetch, t, entry, tooltipText, handleOpenDetail, handleRefresh })
  return () =>
    $.entry.status === 'idle' ? (
      <div className="components-common-ip-geo-cell__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              type: 'button',
              className: 'components-common-ip-geo-cell__action',
              onClick: $.handleFetch,
            })}
          >
            {ui.text($.t('usage.ipGeo.fetch'))}
          </LiquidButton>
        }
      </div>
    ) : $.entry.status === 'loading' ? (
      <div className="components-common-ip-geo-cell__panel-2">
        {
          <svg
            className="components-common-ip-geo-cell__icon"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            {
              <path
                {...ui.dom({
                  strokeLinecap: 'round',
                  strokeLinejoin: 'round',
                  strokeWidth: '2',
                  d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                })}
              />
            }
          </svg>
        }{' '}
        {ui.text($.t('usage.ipGeo.fetching'))}
      </div>
    ) : $.entry.status === 'success' ? (
      <div className="components-common-ip-geo-cell__panel-3">
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              type: 'button',
              className: 'components-common-ip-geo-cell__action-2',
              title: $.tooltipText,
              onClick: $.handleOpenDetail,
            })}
          >
            {ui.text($.entry.label)}
          </LiquidButton>
        }
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              type: 'button',
              className: 'components-common-ip-geo-cell__action-3',
              title: $.t('usage.ipGeo.refreshTitle'),
              onClick: $.handleRefresh,
            })}
          >
            {<Icon {...ui.props({ name: 'refresh', size: 'xs' })} />}
          </LiquidButton>
        }
      </div>
    ) : $.entry.status === 'error' ? (
      <div className="components-common-ip-geo-cell__panel">
        {
          <LiquidButton
            {...ui.props({
              variant: 'ghost',
              type: 'button',
              className: 'components-common-ip-geo-cell__action-4',
              onClick: $.handleFetch,
            })}
          >
            {ui.text($.t('usage.ipGeo.failed'))}
          </LiquidButton>
        }
      </div>
    ) : (
      <div className="components-common-ip-geo-cell__panel-4">{ui.text($.t('usage.ipGeo.private'))}</div>
    )
})
