import { LiquidButton } from '@/components/liquid'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, reactive, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { install, type InstallRequest } from '@/api/setup'
import Icon from '@/components/icons/Icon'
import './SetupWizardView.css'

import * as ui from '@/ui/view'

export default ui.view('SetupWizardView', [], [], [], (_ctx) => {
  const { t } = useI18n()

  const steps = computed(() => [
    { id: 'admin', title: t('setup.admin.title') },
    { id: 'complete', title: t('setup.ready.title') },
  ])

  const currentStep = ref(0)
  const errorMessage = ref('')
  const installSuccess = ref(false)

  const installing = ref(false)
  const confirmPassword = ref('')

  const formData = reactive<InstallRequest>({
    admin: {
      email: '',
      password: '',
    },
  })

  const canProceed = computed(() => {
    const bytes = new TextEncoder().encode(formData.admin.password).length
    return (
      formData.admin.email.trim() !== '' &&
      bytes >= 8 &&
      bytes <= 72 &&
      formData.admin.password === confirmPassword.value
    )
  })

  function nextStep() {
    if (canProceed.value) {
      errorMessage.value = ''
      currentStep.value++
    }
  }

  async function performInstall() {
    installing.value = true
    errorMessage.value = ''

    try {
      await install(formData)
      installSuccess.value = true
      formData.admin.password = ''
      confirmPassword.value = ''
      window.location.assign('/login')
    } catch (error: unknown) {
      const err = error as { response?: { data?: { detail?: string; message?: string } }; message?: string }
      errorMessage.value =
        err.response?.data?.detail || err.response?.data?.message || err.message || 'Installation failed'
    } finally {
      installing.value = false
    }
  }

  const $ = ui.bindings({
    t,
    steps,
    currentStep,
    formData,
    confirmPassword,
    errorMessage,
    installSuccess,
    nextStep,
    canProceed,
    installing,
    performInstall,
  })
  return () => (
    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel">
      {
        <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-2">
          {
            <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-3">
              {
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-4">
                  {
                    <Icon
                      {...ui.props({
                        'data-s-0d0853aac': '',
                        name: 'cog',
                        size: 'xl',
                        className: 'views-setup-setup-wizard-view__icon',
                      })}
                    />
                  }
                </div>
              }
              {
                <h1 data-s-0d0853aac="" className="views-setup-setup-wizard-view__heading">
                  {ui.text($.t('setup.title'))}
                </h1>
              }
              {
                <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description">
                  {ui.text($.t('setup.description'))}
                </p>
              }
            </div>
          }
          {
            <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-5">
              {
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-6">
                  {ui.list($.steps, (step, index) => (
                    <ui.Fragment key={step.id}>
                      {
                        <>
                          {
                            <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-7">
                              {
                                <div
                                  {...ui.dom({
                                    'data-s-0d0853aac': '',
                                    className: [
                                      'views-setup-setup-wizard-view__panel-19',
                                      $.currentStep > index
                                        ? 'views-setup-setup-wizard-view__panel-20'
                                        : $.currentStep === index
                                          ? 'views-setup-setup-wizard-view__panel-21'
                                          : 'views-setup-setup-wizard-view__panel-22',
                                    ],
                                  })}
                                >
                                  {$.currentStep > index ? (
                                    <Icon
                                      {...ui.props({
                                        'data-s-0d0853aac': '',
                                        name: 'check',
                                        size: 'md',
                                        strokeWidth: 2,
                                      })}
                                    />
                                  ) : (
                                    <span data-s-0d0853aac="">{ui.text(index + 1)}</span>
                                  )}
                                </div>
                              }
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-0d0853aac': '',
                                    className: [
                                      'views-setup-setup-wizard-view__text',
                                      $.currentStep >= index
                                        ? 'views-setup-setup-wizard-view__description-5'
                                        : 'views-setup-setup-wizard-view__text-2',
                                    ],
                                  })}
                                >
                                  {ui.text(step.title)}
                                </span>
                              }
                            </div>
                          }
                          {index < $.steps.length - 1 ? (
                            <div
                              {...ui.dom({
                                'data-s-0d0853aac': '',
                                className: [
                                  'views-setup-setup-wizard-view__steps-length',
                                  $.currentStep > index
                                    ? 'views-setup-setup-wizard-view__steps-length-2'
                                    : 'views-setup-setup-wizard-view__steps-length-3',
                                ],
                              })}
                            />
                          ) : null}
                        </>
                      }
                    </ui.Fragment>
                  ))}
                </div>
              }
            </div>
          }
          {
            <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-8">
              {$.currentStep === 0 ? (
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-9">
                  {
                    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-10">
                      {
                        <h2 data-s-0d0853aac="" className="views-setup-setup-wizard-view__heading-2">
                          {ui.text($.t('setup.admin.title'))}
                        </h2>
                      }
                      {
                        <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-2">
                          {ui.text($.t('setup.admin.description'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-0d0853aac="">
                      {
                        <label data-s-0d0853aac="" className="input-label">
                          {ui.text($.t('setup.admin.email'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d0853aac': '',
                              type: 'email',
                              className: 'input',
                              placeholder: 'admin@example.com',
                            },
                            ui.control(
                              'input',
                              'email',
                              $.formData.admin.email,
                              ($next: any) => {
                                $.formData.admin.email = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0d0853aac="">
                      {
                        <label data-s-0d0853aac="" className="input-label">
                          {ui.text($.t('setup.admin.password'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d0853aac': '',
                              type: 'password',
                              className: 'input',
                              placeholder: $.t('setup.admin.passwordPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.formData.admin.password,
                              ($next: any) => {
                                $.formData.admin.password = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div data-s-0d0853aac="">
                      {
                        <label data-s-0d0853aac="" className="input-label">
                          {ui.text($.t('setup.admin.confirmPassword'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              'data-s-0d0853aac': '',
                              type: 'password',
                              className: 'input',
                              placeholder: $.t('setup.admin.confirmPasswordPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'password',
                              $.confirmPassword,
                              ($next: any) => {
                                $.confirmPassword = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {$.confirmPassword && $.formData.admin.password !== $.confirmPassword ? (
                        <p data-s-0d0853aac="" className="input-error-text">
                          {ui.text($.t('setup.admin.passwordMismatch'))}
                        </p>
                      ) : null}
                    </div>
                  }
                </div>
              ) : null}
              {$.currentStep === 1 ? (
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-9">
                  {
                    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-10">
                      {
                        <h2 data-s-0d0853aac="" className="views-setup-setup-wizard-view__heading-2">
                          {ui.text($.t('setup.ready.title'))}
                        </h2>
                      }
                      {
                        <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-2">
                          {ui.text($.t('setup.ready.description'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-13">
                      {
                        <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-14">
                          {
                            <h3 data-s-0d0853aac="" className="views-setup-setup-wizard-view__heading-3">
                              {ui.text($.t('setup.ready.database'))}
                            </h3>
                          }
                          {
                            <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-5">
                              {' SQLite '}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-14">
                          {
                            <h3 data-s-0d0853aac="" className="views-setup-setup-wizard-view__heading-3">
                              {ui.text($.t('setup.ready.adminEmail'))}
                            </h3>
                          }
                          {
                            <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-5">
                              {ui.text($.formData.admin.email)}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.errorMessage ? (
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-15">
                  {
                    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-16">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d0853aac': '',
                            name: 'exclamationCircle',
                            size: 'md',
                            className: 'views-setup-setup-wizard-view__icon-4',
                          })}
                        />
                      }
                      {
                        <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-6">
                          {ui.text($.errorMessage)}
                        </p>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {$.installSuccess ? (
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-17">
                  {
                    <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-16">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d0853aac': '',
                            name: 'checkCircle',
                            size: 'md',
                            className: 'views-setup-setup-wizard-view__icon-6',
                          })}
                        />
                      }
                      {
                        <div data-s-0d0853aac="">
                          {
                            <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-7">
                              {ui.text($.t('setup.status.completed'))}
                            </p>
                          }
                          {
                            <p data-s-0d0853aac="" className="views-setup-setup-wizard-view__description-8">
                              {ui.text($.t('setup.status.redirecting'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              ) : null}
              {
                <div data-s-0d0853aac="" className="views-setup-setup-wizard-view__panel-18">
                  {$.currentStep > 0 && !$.installSuccess ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-0d0853aac': '',
                        variant: 'outline',
                        onClick: () => {
                          $.currentStep--
                        },
                        className: 'btn btn-secondary',
                      })}
                    >
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d0853aac': '',
                            name: 'chevronLeft',
                            size: 'sm',
                            className: 'views-setup-setup-wizard-view__icon-7',
                            strokeWidth: 2,
                          })}
                        />
                      }{' '}
                      {ui.text($.t('common.back'))}
                    </LiquidButton>
                  ) : (
                    <div data-s-0d0853aac="" />
                  )}
                  {$.currentStep < $.steps.length - 1 ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-0d0853aac': '',
                        onClick: $.nextStep,
                        disabled: !$.canProceed,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text($.t('common.next'))}{' '}
                      {
                        <Icon
                          {...ui.props({
                            'data-s-0d0853aac': '',
                            name: 'chevronRight',
                            size: 'sm',
                            className: 'views-setup-setup-wizard-view__icon-8',
                            strokeWidth: 2,
                          })}
                        />
                      }
                    </LiquidButton>
                  ) : !$.installSuccess ? (
                    <LiquidButton
                      {...ui.props({
                        'data-s-0d0853aac': '',
                        'aria-busy': $.installing,
                        onClick: $.performInstall,
                        disabled: $.installing,
                        className: 'btn btn-primary',
                      })}
                    >
                      {
                        <LoadingButtonContent
                          {...ui.props({
                            'data-s-0d0853aac': '',
                            loading: $.installing,
                            loadingText: $.t('setup.status.installing'),
                          })}
                        >
                          {ui.text($.t('setup.status.completeInstallation'))}
                        </LoadingButtonContent>
                      }
                    </LiquidButton>
                  ) : null}
                </div>
              }
            </div>
          }
        </div>
      }
    </div>
  )
})
