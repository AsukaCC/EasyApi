import { LiquidBadge } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import { getMyErrorDetail } from '@/api/usage'
import { formatDateTime } from '@/utils/format'
import type { UserErrorRequestDetail } from '@/types'

import * as ui from '@/ui/view'

export default ui.view('UserErrorDetailModal', ['show', 'errorId'], ['onUpdateShow'], ['show'], (ctx) => {
  const props = ctx.inputs<{
    show: boolean
    errorId: string | null
  }>()

  const emit = ctx.events<{
    (e: 'update:show', v: boolean): void
  }>()

  const { t } = useI18n()

  const loading = ref(false)
  const loadError = ref(false)
  const detail = ref<UserErrorRequestDetail | null>(null)
  let requestVersion = 0

  watch(
    () => [props.show, props.errorId] as const,
    ([show, id], _, onCleanup) => {
      onCleanup(() => {
        requestVersion++
      })
      if (show && id != null) {
        fetchDetail(id)
      } else if (!show) {
        detail.value = null
        loadError.value = false
      }
    },
  )

  async function fetchDetail(id: string) {
    const version = ++requestVersion
    loading.value = true
    loadError.value = false
    detail.value = null
    try {
      const result = await getMyErrorDetail(id)
      if (version === requestVersion) detail.value = result
    } catch (e) {
      if (version !== requestVersion) return
      console.error('[UserErrorDetailModal] Failed to load error detail:', e)
      loadError.value = true
    } finally {
      if (version === requestVersion) loading.value = false
    }
  }

  function statusVariant(code: number): 'destructive' | 'warning' | 'secondary' {
    if (code >= 500) return 'destructive'
    if (code === 429) return 'warning'
    return 'secondary'
  }

  const $ = ui.bindings({ t, emit, loading, loadError, formatDateTime, detail, statusVariant })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('usage.errors.detail.title'),
        width: 'wide',
        onClose: () => {
          $.emit('update:show', false)
        },
      })}
    >
      {$.loading ? (
        <LoadingState
          {...ui.props({
            variant: 'section',
            size: 'sm',
            className: 'components-user-user-error-detail-modal__panel',
          })}
        />
      ) : $.loadError ? (
        <div className="components-user-user-error-detail-modal__panel-2">
          {ui.text($.t('usage.errors.detail.loadFailed'))}
        </div>
      ) : $.detail ? (
        <div className="components-user-user-error-detail-modal__panel-3">
          {
            <div className="components-user-user-error-detail-modal__panel-4">
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.time'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.formatDateTime($.detail.created_at))}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.model'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.detail.model || '-')}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.endpoint'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.detail.inbound_endpoint || '-')}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.status'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description-2">
                      {
                        <LiquidBadge size="sm" variant={$.statusVariant($.detail.status_code)}>
                          {ui.text($.detail.status_code || '-')}
                        </LiquidBadge>
                      }
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.category'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.t('usage.errors.categories.' + $.detail.category))}
                    </p>
                  }
                </div>
              }
              {
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.platform'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.detail.platform || '-')}
                    </p>
                  }
                </div>
              }
              {$.detail.upstream_status_code != null ? (
                <div>
                  {
                    <span className="components-user-user-error-detail-modal__text">
                      {ui.text($.t('usage.errors.detail.upstreamStatus'))}
                    </span>
                  }
                  {
                    <p className="components-user-user-error-detail-modal__description">
                      {ui.text($.detail.upstream_status_code)}
                    </p>
                  }
                </div>
              ) : null}
            </div>
          }
          {$.detail.message ? (
            <div>
              {
                <span className="components-user-user-error-detail-modal__text">
                  {ui.text($.t('usage.errors.message'))}
                </span>
              }
              {
                <p className="components-user-user-error-detail-modal__description-3">
                  {ui.text($.detail.message)}
                </p>
              }
            </div>
          ) : null}
          {$.detail.error_body ? (
            <div>
              {
                <span className="components-user-user-error-detail-modal__text">
                  {ui.text($.t('usage.errors.detail.responseBody'))}
                </span>
              }
              {
                <pre className="components-user-user-error-detail-modal__pre">
                  {ui.text($.detail.error_body)}
                </pre>
              }
            </div>
          ) : null}
        </div>
      ) : null}
    </BaseDialog>
  )
})
