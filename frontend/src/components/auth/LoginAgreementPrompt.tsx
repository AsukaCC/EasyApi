import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import type { LoginAgreementDocument } from '@/types'
import { RouterLink } from '@/router/navigation'
import './LoginAgreementPrompt.css'

import * as ui from '@/ui/view'

export default ui.view(
  'LoginAgreementPrompt',
  ['visible'],
  ['onAccept', 'onReject', 'onOpen'],
  ['accepted', 'visible'],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.defaults<{
      accepted: boolean
      documents: LoginAgreementDocument[]
      mode: 'modal' | 'checkbox' | string
      updatedAt?: string
      visible: boolean
    }>({
      updatedAt: '',
    })

    const emit = ctx.events<{
      accept: []
      reject: []
      open: []
    }>()

    const dialogVisible = computed(() => props.visible && documents.value.length > 0)
    const documents = computed(() => props.documents.filter((doc) => doc.title.trim()))
    const updatedAt = computed(() => props.updatedAt || '')
    const accepted = computed(() => props.accepted)
    const mode = computed(() => (props.mode === 'checkbox' ? 'checkbox' : 'modal'))

    function documentRoute(doc: LoginAgreementDocument) {
      return {
        name: 'LegalDocument',
        params: {
          documentId: doc.id || doc.title,
        },
      }
    }

    function handleCheckboxChange(event: Event): void {
      const checked = (event.target as HTMLInputElement).checked
      if (checked) {
        emit('accept')
      } else {
        emit('reject')
      }
    }

    function documentIcon(index: number, title: string): 'document' | 'shield' | 'globe' | 'cog' {
      const normalizedTitle = title.toLowerCase()
      if (
        normalizedTitle.includes('policy') ||
        normalizedTitle.includes('privacy') ||
        title.includes('政策') ||
        title.includes('隐私')
      ) {
        return 'shield'
      }
      if (
        normalizedTitle.includes('country') ||
        normalizedTitle.includes('region') ||
        title.includes('国家') ||
        title.includes('地区')
      ) {
        return 'globe'
      }
      if (index === 3) {
        return 'cog'
      }
      return 'document'
    }

    const $ = ui.bindings({
      accepted,
      handleCheckboxChange,
      t,
      documents,
      documentRoute,
      mode,
      emit,
      updatedAt,
      documentIcon,
      dialogVisible,
    })
    return () => (
      <>
        {$.mode === 'checkbox' && $.documents.length > 0 ? (
          <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel">
            {
              <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel-2">
                {
                  <input
                    {...ui.dom({
                      'data-s-a10aed7e9': '',
                      id: 'login-agreement-consent',
                      type: 'checkbox',
                      checked: $.accepted,
                      className: 'components-auth-login-agreement-prompt__field',
                      onNativeChange: $.handleCheckboxChange,
                    })}
                  />
                }
                {
                  <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel-3">
                    {
                      <p data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__description">
                        {
                          <label
                            data-s-a10aed7e9=""
                            htmlFor="login-agreement-consent"
                            className="components-auth-login-agreement-prompt__label"
                          >
                            {ui.text($.t('legal.loginAgreementPrompt.checkboxPrefix'))}
                          </label>
                        }
                        {ui.list($.documents, (doc, index) => (
                          <ui.Fragment key={doc.id || doc.title}>
                            {
                              <>
                                {
                                  <RouterLink
                                    {...ui.props({
                                      'data-s-a10aed7e9': '',
                                      to: $.documentRoute(doc),
                                      target: '_blank',
                                      rel: 'noopener noreferrer',
                                      className: 'components-auth-login-agreement-prompt__router-link',
                                    })}
                                  >
                                    {ui.text(doc.title)}
                                  </RouterLink>
                                }
                                {index < $.documents.length - 1 ? (
                                  <span data-s-a10aed7e9="">
                                    {ui.text($.t('legal.loginAgreementPrompt.documentSeparator'))}
                                  </span>
                                ) : null}
                              </>
                            }
                          </ui.Fragment>
                        ))}
                      </p>
                    }
                  </div>
                }
              </div>
            }
          </div>
        ) : !$.accepted && $.documents.length > 0 ? (
          <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel-4">
            {
              <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel-5">
                {
                  <Icon
                    {...ui.props({
                      'data-s-a10aed7e9': '',
                      name: 'shield',
                      size: 'sm',
                      className: 'components-auth-login-agreement-prompt__icon',
                    })}
                  />
                }
                {
                  <div data-s-a10aed7e9="" className="components-auth-login-agreement-prompt__panel-3">
                    {
                      <p
                        data-s-a10aed7e9=""
                        className="components-auth-login-agreement-prompt__description-2"
                      >
                        {ui.text($.t('legal.loginAgreementPrompt.noticeTitle'))}
                      </p>
                    }
                    {
                      <p
                        data-s-a10aed7e9=""
                        className="components-auth-login-agreement-prompt__description-3"
                      >
                        {ui.text($.t('legal.loginAgreementPrompt.noticeDescription'))}
                      </p>
                    }
                  </div>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-a10aed7e9': '',
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-auth-login-agreement-prompt__action',
                      onClick: () => {
                        $.emit('open')
                      },
                    })}
                  >
                    {ui.text($.t('legal.loginAgreementPrompt.viewTerms'))}
                  </LiquidButton>
                }
              </div>
            }
          </div>
        ) : null}
        {
          <ui.Portal {...ui.props({ 'data-s-a10aed7e9': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-a10aed7e9': '', name: 'agreement-fade' })}>
                {$.dialogVisible ? (
                  <div
                    data-s-a10aed7e9=""
                    className="components-auth-login-agreement-prompt__panel-6 modal-overlay"
                  >
                    {
                      <div
                        data-s-a10aed7e9=""
                        className="components-auth-login-agreement-prompt__panel-7 modal-content"
                      >
                        {
                          <div
                            data-s-a10aed7e9=""
                            className="components-auth-login-agreement-prompt__panel-8"
                          >
                            {
                              <div
                                data-s-a10aed7e9=""
                                className="components-auth-login-agreement-prompt__panel-9"
                              >
                                {
                                  <span
                                    data-s-a10aed7e9=""
                                    className="components-auth-login-agreement-prompt__text"
                                  >
                                    {
                                      <Icon
                                        {...ui.props({ 'data-s-a10aed7e9': '', name: 'shield', size: 'md' })}
                                      />
                                    }
                                  </span>
                                }
                                {
                                  <div
                                    data-s-a10aed7e9=""
                                    className="components-auth-login-agreement-prompt__panel-3"
                                  >
                                    {
                                      <div
                                        data-s-a10aed7e9=""
                                        className="components-auth-login-agreement-prompt__panel-10"
                                      >
                                        {
                                          <h2
                                            data-s-a10aed7e9=""
                                            className="components-auth-login-agreement-prompt__heading"
                                          >
                                            {ui.text($.t('legal.loginAgreementPrompt.dialogTitle'))}
                                          </h2>
                                        }
                                        {$.updatedAt ? (
                                          <span
                                            data-s-a10aed7e9=""
                                            className="components-auth-login-agreement-prompt__text-2"
                                          >
                                            {ui.text($.updatedAt)}
                                          </span>
                                        ) : null}
                                      </div>
                                    }
                                    {
                                      <p
                                        data-s-a10aed7e9=""
                                        className="components-auth-login-agreement-prompt__description-4"
                                      >
                                        {ui.text(
                                          $.t('legal.loginAgreementPrompt.dialogDescription', {
                                            date: $.updatedAt || $.t('legal.loginAgreementPrompt.recently'),
                                          }),
                                        )}
                                      </p>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-a10aed7e9=""
                            className="components-auth-login-agreement-prompt__panel-11"
                          >
                            {
                              <div
                                data-s-a10aed7e9=""
                                className="components-auth-login-agreement-prompt__panel-12"
                              >
                                {
                                  <p
                                    data-s-a10aed7e9=""
                                    className="components-auth-login-agreement-prompt__description-5"
                                  >
                                    {ui.text($.t('legal.loginAgreementPrompt.relatedDocuments'))}
                                  </p>
                                }
                              </div>
                            }
                            {
                              <div
                                data-s-a10aed7e9=""
                                className="components-auth-login-agreement-prompt__panel-13"
                              >
                                {ui.list($.documents, (doc, index) => (
                                  <RouterLink
                                    key={doc.id || doc.title}
                                    {...ui.props({
                                      'data-s-a10aed7e9': '',
                                      to: $.documentRoute(doc),
                                      target: '_blank',
                                      rel: 'noopener noreferrer',
                                      className: 'components-auth-login-agreement-prompt__router-link-2',
                                    })}
                                  >
                                    {
                                      <span
                                        data-s-a10aed7e9=""
                                        className="components-auth-login-agreement-prompt__text-3"
                                      >
                                        {
                                          <Icon
                                            {...ui.props({
                                              'data-s-a10aed7e9': '',
                                              name: $.documentIcon(index, doc.title),
                                              size: 'sm',
                                            })}
                                          />
                                        }
                                      </span>
                                    }
                                    {
                                      <span
                                        data-s-a10aed7e9=""
                                        className="components-auth-login-agreement-prompt__panel-3"
                                      >
                                        {
                                          <span
                                            data-s-a10aed7e9=""
                                            className="components-auth-login-agreement-prompt__text-4"
                                          >
                                            {ui.text(doc.title)}
                                          </span>
                                        }
                                      </span>
                                    }
                                    {
                                      <span
                                        data-s-a10aed7e9=""
                                        className="components-auth-login-agreement-prompt__text-5"
                                      >
                                        {
                                          <Icon
                                            {...ui.props({
                                              'data-s-a10aed7e9': '',
                                              name: 'externalLink',
                                              size: 'sm',
                                            })}
                                          />
                                        }
                                      </span>
                                    }
                                  </RouterLink>
                                ))}
                              </div>
                            }
                          </div>
                        }
                        {
                          <div
                            data-s-a10aed7e9=""
                            className="components-auth-login-agreement-prompt__panel-14"
                          >
                            {
                              <div
                                data-s-a10aed7e9=""
                                className="components-auth-login-agreement-prompt__panel-15"
                              >
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      'data-s-a10aed7e9': '',
                                      variant: 'ghost',
                                      type: 'button',
                                      className: 'components-auth-login-agreement-prompt__action-2',
                                      onClick: () => {
                                        $.emit('reject')
                                      },
                                    })}
                                  >
                                    {ui.text($.t('legal.loginAgreementPrompt.reject'))}
                                  </LiquidButton>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      'data-s-a10aed7e9': '',
                                      variant: 'ghost',
                                      type: 'button',
                                      className: 'components-auth-login-agreement-prompt__action-3',
                                      onClick: () => {
                                        $.emit('accept')
                                      },
                                    })}
                                  >
                                    {ui.text($.t('legal.loginAgreementPrompt.accept'))}
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        }
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
      </>
    )
  },
)
