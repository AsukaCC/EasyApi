import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import LoadingState from '@/components/common/LoadingState'
import { onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import AppLayout from '@/components/layout/AppLayout'
import { usageGuideAPI } from '@/api/usageGuide'
import './UsageGuideView.css'

import * as ui from '@/ui/view'

export default ui.view('UsageGuideView', [], [], [], (_ctx) => {
  const { t, locale } = useI18n()
  const loading = ref(false)
  const error = ref(false)
  const renderedHtml = ref('')
  const updatedAt = ref('')

  function formatUpdatedAt(value: string): string {
    try {
      return formatDateWithOptions(new Date(value), { dateStyle: 'medium' }, locale.value)
    } catch {
      return value
    }
  }

  async function load() {
    loading.value = true
    error.value = false
    try {
      const response = await usageGuideAPI.get()
      updatedAt.value = response.updated_at || ''
      const html = marked.parse(response.content_md || '') as string
      renderedHtml.value = DOMPurify.sanitize(html)
    } catch {
      error.value = true
      renderedHtml.value = ''
    } finally {
      loading.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({ t, updatedAt, formatUpdatedAt, loading, load, error, renderedHtml })
  return () => (
    <AppLayout {...ui.props({ 'data-s-1ddbc35ae': '' })}>
      {
        <main data-s-1ddbc35ae="" className="usage-guide-page page-stack">
          {
            <section data-s-1ddbc35ae="" className="usage-guide-card card">
              {
                <header data-s-1ddbc35ae="" className="usage-guide-header">
                  {
                    <div data-s-1ddbc35ae="">
                      {<h1 data-s-1ddbc35ae="">{ui.text($.t('usageGuide.title'))}</h1>}
                      {<p data-s-1ddbc35ae="">{ui.text($.t('usageGuide.description'))}</p>}
                    </div>
                  }
                  {$.updatedAt ? (
                    <time {...ui.dom({ 'data-s-1ddbc35ae': '', datetime: $.updatedAt })}>
                      {ui.text($.formatUpdatedAt($.updatedAt))}
                    </time>
                  ) : null}
                </header>
              }
              {$.loading ? (
                <LoadingState {...ui.props({ 'data-s-1ddbc35ae': '', variant: 'page' })} />
              ) : $.error ? (
                <div data-s-1ddbc35ae="" className="usage-guide-state usage-guide-state--error">
                  {<p data-s-1ddbc35ae="">{ui.text($.t('usageGuide.loadFailed'))}</p>}
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-1ddbc35ae': '',
                        variant: 'outline',
                        type: 'button',
                        className: 'btn btn-secondary',
                        onClick: $.load,
                      })}
                    >
                      {ui.text($.t('common.retry'))}
                    </LiquidButton>
                  }
                </div>
              ) : !$.renderedHtml ? (
                <div data-s-1ddbc35ae="" className="usage-guide-state">
                  {ui.text($.t('usageGuide.empty'))}
                </div>
              ) : (
                <div
                  {...ui.dom({
                    'data-s-1ddbc35ae': '',
                    className: 'usage-guide-content markdown-body',
                    dangerouslySetInnerHTML: { __html: $.renderedHtml },
                  })}
                />
              )}
            </section>
          }
        </main>
      }
    </AppLayout>
  )
})
