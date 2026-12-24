import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { Icon } from '@/components/icons'
import type { ModelFingerprintSnapshot } from '@/api/admin/modelFingerprint'
import './ModelFingerprintResult.css'

import * as ui from '@/ui/view'

export default ui.view('ModelFingerprintResult', ['snapshot', 'compact'], [], ['compact'], (ctx) => {
  const props = ctx.inputs<{ snapshot: ModelFingerprintSnapshot | null; compact?: boolean }>()
  const { t } = useI18n()
  const percent = (value: number) => `${(value * 100).toFixed(1)}%`
  const visibleModels = computed(() => {
    const result = props.snapshot?.result
    const models = result?.models || []
    if (!props.compact) return models.slice(0, 3)
    if (result?.decision === 'reject') return []
    if (result?.accepted_model) return models.filter((item) => item.model === result.accepted_model)
    return models.length
      ? [models.reduce((top, item) => (item.probability > top.probability ? item : top))]
      : []
  })
  const displayedFamilies = computed(() => {
    const result = props.snapshot?.result
    const families = result?.families || []
    if (result?.unknown_probability == null) return families
    return [
      ...families,
      {
        family: 'unknown',
        display_name: t('admin.accounts.fingerprint.unknown'),
        probability: result.unknown_probability,
      },
    ]
  })
  function familyColor(family: string) {
    if (family === 'gpt') return 'fingerprint-gpt'
    if (family === 'claude') return 'fingerprint-claude'
    return 'fingerprint-unknown'
  }
  const familyLabel = computed(() =>
    displayedFamilies.value.map((f) => `${f.display_name} ${percent(f.probability)}`).join(', '),
  )
  const rejectReason = computed(() => {
    const reason = props.snapshot?.result?.reject_reason
    return t(
      `admin.accounts.fingerprint.rejectReasons.${
        reason === 'outside_library_or_incompatible' ||
        reason === 'insufficient_margin_over_rival' ||
        reason === 'below_absolute_probability_floor'
          ? reason
          : 'default'
      }`,
    )
  })

  const $ = ui.bindings({
    t,
    rejectReason,
    familyLabel,
    displayedFamilies,
    familyColor,
    percent,
    visibleModels,
  })
  return () =>
    ctx.props.snapshot ? (
      <div
        {...ui.dom({
          'data-s-6699ab7db': '',
          className: [
            'fingerprint-result',
            {
              'fingerprint-result--compact': ctx.props.compact,
            },
          ],
        })}
      >
        {!ctx.props.compact ? (
          <div
            {...ui.dom({
              'data-s-6699ab7db': '',
              className: 'fingerprint-model',
              title: ctx.props.snapshot.model,
            })}
          >
            {ui.text(ctx.props.snapshot.model)}
          </div>
        ) : null}
        {ctx.props.snapshot.status === 'queued' || ctx.props.snapshot.status === 'waiting' ? (
          <div data-s-6699ab7db="" className="fingerprint-status" role="status">
            {<Icon {...ui.props({ 'data-s-6699ab7db': '', name: 'clock', size: 'sm' })} />}{' '}
            {ui.text(
              $.t(`admin.accounts.fingerprint.queue.${ctx.props.snapshot.queue_reason || 'workers_busy'}`),
            )}
          </div>
        ) : ctx.props.snapshot.status === 'cancelled' ? (
          <div data-s-6699ab7db="" className="fingerprint-skipped" role="status">
            {ui.text($.t('admin.accounts.fingerprint.cancelled'))}
          </div>
        ) : ctx.props.snapshot.status === 'running' ? (
          <div data-s-6699ab7db="" className="fingerprint-status" role="status">
            {
              <Icon
                {...ui.props({
                  'data-s-6699ab7db': '',
                  name: 'refresh',
                  size: 'sm',
                  className: 'fingerprint-spin',
                })}
              />
            }{' '}
            {ui.text(
              $.t('admin.accounts.fingerprint.progress', {
                count:
                  ctx.props.snapshot.sampling_mode === 'independent'
                    ? ctx.props.snapshot.valid
                    : ctx.props.snapshot.completed,
                total: ctx.props.snapshot.total,
              }),
            )}
          </div>
        ) : ctx.props.snapshot.status === 'skipped' ? (
          <div
            {...ui.dom({
              'data-s-6699ab7db': '',
              className: 'fingerprint-skipped',
              role: 'status',
              title: $.t(`admin.accounts.fingerprint.skips.${ctx.props.snapshot.error}`),
            })}
          >
            {ui.text($.t(`admin.accounts.fingerprint.skips.${ctx.props.snapshot.error}`))}
          </div>
        ) : ctx.props.snapshot.status === 'failed' ? (
          <div
            {...ui.dom({
              'data-s-6699ab7db': '',
              className: 'fingerprint-error',
              role: 'status',
              title: $.t(
                `admin.accounts.fingerprint.errors.${ctx.props.snapshot.error || 'upstream_failed'}`,
              ),
            })}
          >
            {ui.text(
              ctx.props.compact && ctx.props.snapshot.error === 'timeout'
                ? $.t('admin.accounts.monitor.timeout')
                : $.t(`admin.accounts.fingerprint.errors.${ctx.props.snapshot.error || 'upstream_failed'}`),
            )}
          </div>
        ) : ctx.props.snapshot.result ? (
          <>
            {ctx.props.snapshot.result.decision === 'reject' ? (
              <div
                {...ui.dom({
                  'data-s-6699ab7db': '',
                  className: 'fingerprint-skipped',
                  title: $.rejectReason,
                })}
              >
                {ui.text($.t('admin.accounts.fingerprint.notAttributed'))}{' '}
                {!ctx.props.compact ? (
                  <div data-s-6699ab7db="" className="fingerprint-reason">
                    {ui.text($.rejectReason)}
                  </div>
                ) : null}
              </div>
            ) : !ctx.props.compact && ctx.props.snapshot.result.accepted_model ? (
              <div data-s-6699ab7db="" className="fingerprint-verdict">
                {ui.text(
                  $.t('admin.accounts.fingerprint.attributedModel', {
                    model: ctx.props.snapshot.result.accepted_model,
                  }),
                )}
              </div>
            ) : null}
            {!ctx.props.compact ? (
              <div
                {...ui.dom({
                  'data-s-6699ab7db': '',
                  className: 'fingerprint-bar',
                  role: 'img',
                  'aria-label': $.familyLabel,
                  title: $.familyLabel,
                })}
              >
                {ui.list($.displayedFamilies, (family) => (
                  <span
                    key={family.family}
                    {...ui.dom({
                      'data-s-6699ab7db': '',
                      className: $.familyColor(family.family),
                      style: {
                        width: `${family.probability * 100}%`,
                      },
                    })}
                  />
                ))}
              </div>
            ) : null}
            {!ctx.props.compact ? (
              <div data-s-6699ab7db="" className="fingerprint-families">
                {ui.list($.displayedFamilies, (family) => (
                  <span key={family.family} data-s-6699ab7db="">
                    {<i {...ui.dom({ 'data-s-6699ab7db': '', className: $.familyColor(family.family) })} />}{' '}
                    {ui.text(family.display_name)} {ui.text($.percent(family.probability))}
                  </span>
                ))}
              </div>
            ) : null}
            {ui.list($.visibleModels, (item) => (
              <div key={item.model} data-s-6699ab7db="" className="fingerprint-row">
                {
                  <span
                    {...ui.dom({
                      'data-s-6699ab7db': '',
                      className: 'fingerprint-candidate',
                      title: item.model,
                    })}
                  >
                    {ui.text(item.model)}
                  </span>
                }
                {<span data-s-6699ab7db="">{ui.text($.percent(item.probability))}</span>}
                {!ctx.props.compact ? (
                  <div data-s-6699ab7db="" className="fingerprint-model-bar">
                    {
                      <span
                        {...ui.dom({
                          'data-s-6699ab7db': '',
                          style: {
                            width: `${item.probability * 100}%`,
                          },
                        })}
                      />
                    }
                  </div>
                ) : null}
              </div>
            ))}
            {!ctx.props.compact && ctx.props.snapshot.result.models.length > 3 ? (
              <details data-s-6699ab7db="" className="fingerprint-more">
                {
                  <summary data-s-6699ab7db="">
                    {ui.text($.t('admin.accounts.fingerprint.allCandidates'))}
                  </summary>
                }
                {ui.list(ctx.props.snapshot.result.models.slice(3), (item) => (
                  <div key={item.model} data-s-6699ab7db="" className="fingerprint-row">
                    {
                      <span data-s-6699ab7db="" className="fingerprint-candidate">
                        {ui.text(item.model)}
                      </span>
                    }
                    {<span data-s-6699ab7db="">{ui.text($.percent(item.probability))}</span>}
                  </div>
                ))}
              </details>
            ) : null}
          </>
        ) : null}
        {!ctx.props.compact && ctx.props.snapshot.finished_at ? (
          <time data-s-6699ab7db="" className="fingerprint-time">
            {ui.text(new Date(ctx.props.snapshot.finished_at).toLocaleString())}
          </time>
        ) : null}
      </div>
    ) : null
})
