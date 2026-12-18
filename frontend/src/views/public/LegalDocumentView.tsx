import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, ref } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { getLocale } from '@/i18n'
import { sanitizeUrl } from '@/utils/url'
import { useAppStore } from '@/stores/app'
import type { LoginAgreementDocument } from '@/types'
import zhAdminCompliance from '../../../../docs/legal/admin-compliance.zh.md?raw'
import enAdminCompliance from '../../../../docs/legal/admin-compliance.en.md?raw'
import { RouterLink } from '@/router/navigation'
import './LegalDocumentView.css'

import * as ui from '@/ui/view'

export default ui.view('LegalDocumentView', [], [], [], (_ctx) => {
  type LegalDocumentIcon = 'document' | 'shield' | 'globe' | 'cog'

  const route = useRoute()
  const { t } = useI18n()
  const appStore = useAppStore()
  const settings = computed(() => appStore.cachedPublicSettings)
  const loading = ref(!settings.value)
  const loadError = ref(false)

  marked.setOptions({
    breaks: true,
    gfm: true,
  })

  const documentId = computed(() => String(route.params.documentId || ''))
  const isAdminComplianceDocument = computed(() => documentId.value === 'admin-compliance')
  const documents = computed(() => settings.value?.login_agreement_documents ?? [])
  const siteName = computed(() => settings.value?.site_name || 'EasySub2api')
  const siteLogo = computed(() =>
    sanitizeUrl(settings.value?.site_logo || '', {
      allowRelative: true,
      allowDataUrl: true,
    }),
  )
  const updatedAt = computed(() =>
    isAdminComplianceDocument.value ? '' : settings.value?.login_agreement_updated_at || '',
  )
  const documentTypeLabel = computed(() =>
    isAdminComplianceDocument.value ? t('legal.adminCompliance') : t('legal.loginAgreement'),
  )

  const currentDocument = computed<LoginAgreementDocument | null>(() => {
    if (isAdminComplianceDocument.value) {
      return {
        id: 'admin-compliance',
        title: t('adminCompliance.title'),
        content_md: getLocale() === 'zh' ? zhAdminCompliance : enAdminCompliance,
      }
    }
    const id = documentId.value
    if (!id) {
      return null
    }
    return documents.value.find((doc) => doc.id === id) ?? null
  })

  const hasContent = computed(() => Boolean(currentDocument.value?.content_md?.trim()))

  const renderedHtml = computed(() => {
    const content = currentDocument.value?.content_md?.trim() || ''
    if (!content) {
      return ''
    }
    const html = marked.parse(content) as string
    return DOMPurify.sanitize(html)
  })

  const documentIcon = computed<LegalDocumentIcon>(() => {
    const title = currentDocument.value?.title || ''
    if (title.includes('政策') || title.includes('隐私')) {
      return 'shield'
    }
    if (title.includes('国家') || title.includes('地区')) {
      return 'globe'
    }
    if (title.includes('特定')) {
      return 'cog'
    }
    return 'document'
  })

  onMounted(async () => {
    loadError.value = false
    const loadedSettings = await appStore.fetchPublicSettings()
    if (!loadedSettings) {
      loadError.value = true
    }
    loading.value = false
  })

  const $ = ui.bindings({
    siteLogo,
    siteName,
    settings,
    t,
    loading,
    loadError,
    currentDocument,
    documentIcon,
    documentTypeLabel,
    updatedAt,
    renderedHtml,
    hasContent,
  })
  return () => (
    <div data-s-8089ba152="" className="views-public-legal-document-view__panel">
      {
        <header data-s-8089ba152="" className="views-public-legal-document-view__header">
          {
            <div data-s-8089ba152="" className="views-public-legal-document-view__panel-2">
              {
                <RouterLink
                  {...ui.props({
                    'data-s-8089ba152': '',
                    to: '/home',
                    className: 'views-public-legal-document-view__router-link',
                  })}
                >
                  {$.settings ? (
                    <>
                      {
                        <span data-s-8089ba152="" className="views-public-legal-document-view__text">
                          {
                            <img
                              {...ui.dom({
                                'data-s-8089ba152': '',
                                src: $.siteLogo || '/logo.svg',
                                alt: 'Logo',
                                className: 'views-public-legal-document-view__image',
                              })}
                            />
                          }
                        </span>
                      }
                      {
                        <span data-s-8089ba152="" className="views-public-legal-document-view__text-2">
                          {ui.text($.siteName)}
                        </span>
                      }
                    </>
                  ) : (
                    <>
                      {
                        <span
                          data-s-8089ba152=""
                          className="views-public-legal-document-view__text-3"
                          aria-hidden="true"
                        />
                      }
                      {
                        <span
                          data-s-8089ba152=""
                          className="views-public-legal-document-view__text-4"
                          aria-hidden="true"
                        />
                      }
                    </>
                  )}
                </RouterLink>
              }
              {
                <RouterLink
                  {...ui.props({
                    'data-s-8089ba152': '',
                    to: '/login',
                    className: 'views-public-legal-document-view__router-link-2',
                  })}
                >
                  {ui.text($.t('home.login'))}
                </RouterLink>
              }
            </div>
          }
        </header>
      }
      {
        <main data-s-8089ba152="" className="views-public-legal-document-view__main">
          {$.loading ? (
            <LoadingState {...ui.props({ 'data-s-8089ba152': '', variant: 'page' })} />
          ) : $.loadError ? (
            <section data-s-8089ba152="" className="views-public-legal-document-view__section card-body">
              {
                <h1 data-s-8089ba152="" className="views-public-legal-document-view__heading">
                  {ui.text($.t('legal.loadFailed'))}
                </h1>
              }
              {
                <p data-s-8089ba152="" className="views-public-legal-document-view__description">
                  {ui.text($.t('legal.retryLater'))}
                </p>
              }
            </section>
          ) : !$.currentDocument ? (
            <section data-s-8089ba152="" className="views-public-legal-document-view__section-2 card-body">
              {
                <div data-s-8089ba152="" className="views-public-legal-document-view__panel-5">
                  {
                    <span data-s-8089ba152="" className="views-public-legal-document-view__text-5">
                      {<Icon {...ui.props({ 'data-s-8089ba152': '', name: 'document', size: 'sm' })} />}
                    </span>
                  }
                  {
                    <div data-s-8089ba152="">
                      {
                        <h1 data-s-8089ba152="" className="views-public-legal-document-view__heading-2">
                          {ui.text($.t('legal.notFound'))}
                        </h1>
                      }
                      {
                        <p data-s-8089ba152="" className="views-public-legal-document-view__description-2">
                          {ui.text($.t('legal.notFoundDescription'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
            </section>
          ) : (
            <article data-s-8089ba152="">
              {
                <div data-s-8089ba152="" className="views-public-legal-document-view__panel-6">
                  {
                    <div data-s-8089ba152="" className="views-public-legal-document-view__panel-7">
                      {
                        <span data-s-8089ba152="" className="views-public-legal-document-view__text-6">
                          {
                            <Icon
                              {...ui.props({ 'data-s-8089ba152': '', name: $.documentIcon, size: 'md' })}
                            />
                          }
                        </span>
                      }
                      {
                        <div data-s-8089ba152="" className="views-public-legal-document-view__panel-8">
                          {
                            <p
                              data-s-8089ba152=""
                              className="views-public-legal-document-view__description-3"
                            >
                              {ui.text($.documentTypeLabel)}
                            </p>
                          }
                          {
                            <h1 data-s-8089ba152="" className="views-public-legal-document-view__heading-3">
                              {ui.text($.currentDocument.title)}
                            </h1>
                          }
                          {$.updatedAt ? (
                            <p
                              data-s-8089ba152=""
                              className="views-public-legal-document-view__description-4"
                            >
                              {ui.text(
                                $.t('legal.updatedAt', {
                                  date: $.updatedAt,
                                }),
                              )}
                            </p>
                          ) : null}
                        </div>
                      }
                    </div>
                  }
                </div>
              }
              {$.hasContent ? (
                <div
                  {...ui.dom({
                    'data-s-8089ba152': '',
                    className: 'legal-document-content',
                    dangerouslySetInnerHTML: { __html: $.renderedHtml },
                  })}
                />
              ) : (
                <div data-s-8089ba152="" className="views-public-legal-document-view__panel-9">
                  {ui.text($.t('legal.empty'))}
                </div>
              )}
            </article>
          )}
        </main>
      }
    </div>
  )
})
