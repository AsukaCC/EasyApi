import { LiquidButton, buttonVariants } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import Icon from '@/components/icons/Icon'
import { RouterLink } from '@/router/navigation'

import * as ui from '@/ui/view'

export default ui.view('NotFoundView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const router = useRouter()

  function goBack(): void {
    router.back()
  }

  const $ = ui.bindings({ t, goBack })
  return () => (
    <div className="views-not-found-view__panel">
      {
        <div className="views-not-found-view__panel-2">
          {<div className="views-not-found-view__panel-3" />}
          {<div className="views-not-found-view__panel-4" />}
        </div>
      }
      {
        <div className="views-not-found-view__panel-5">
          {
            <div className="views-not-found-view__panel-6">
              {
                <div className="views-not-found-view__panel-7">
                  {<span className="views-not-found-view__text">{'404'}</span>}
                  {
                    <div className="views-not-found-view__panel-8">
                      {
                        <div className="views-not-found-view__panel-9">
                          {
                            <svg
                              {...ui.dom({
                                className: 'views-not-found-view__icon',
                                fill: 'none',
                                viewBox: '0 0 24 24',
                                stroke: 'currentColor',
                                strokeWidth: '1.5',
                              })}
                            >
                              {
                                <path
                                  strokeLinecap="round"
                                  strokeLinejoin="round"
                                  d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z"
                                />
                              }
                            </svg>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div className="views-not-found-view__panel-6">
              {<h1 className="views-not-found-view__heading">{ui.text($.t('errors.pageNotFound'))}</h1>}
              {
                <p className="views-not-found-view__description">
                  {ui.text($.t('common.pageNotFoundDescription'))}
                </p>
              }
            </div>
          }
          {
            <div className="views-not-found-view__panel-10">
              {
                <LiquidButton
                  {...ui.props({ variant: 'outline', onClick: $.goBack, className: '' })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'arrowLeft',
                        size: 'md',
                        className: 'views-not-found-view__icon-2',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('common.back'))}
                </LiquidButton>
              }
              {
                <RouterLink {...ui.props({ to: '/dashboard', className: buttonVariants({ variant: 'default' }) })}>
                  {
                    <Icon
                      {...ui.props({ name: 'home', size: 'md', className: 'views-not-found-view__icon-2' })}
                    />
                  }{' '}
                  {ui.text($.t('home.goToDashboard'))}
                </RouterLink>
              }
            </div>
          }
          {
            <p className="views-not-found-view__description-2">
              {ui.text($.t('common.needHelp'))}{' '}
              {
                <a {...ui.dom({ href: '#', className: 'views-not-found-view__link' })}>
                  {ui.text($.t('common.contactSupport'))}
                </a>
              }
            </p>
          }
        </div>
      }
    </div>
  )
})
