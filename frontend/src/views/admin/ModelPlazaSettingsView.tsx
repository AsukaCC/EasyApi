import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import AppLayout from '@/components/layout/AppLayout'
import LoadingState from '@/components/common/LoadingState'
import LiquidTextField from '@/components/common/LiquidTextField'
import Toggle from '@/components/common/Toggle'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import PlazaDescription from '@/components/modelPlaza/PlazaDescription'
import { settingsAPI, type SystemSettings, type UpdateSettingsRequest } from '@/api/admin/settings'
import { useAppStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import './ModelPlazaSettingsView.css'

import * as ui from '@/ui/view'

export default ui.view('ModelPlazaSettingsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const app = useAppStore()
  const prefix = 'admin.settings.features.modelPlaza.'
  const saved = ref<{ auth: boolean; note: string }>()
  const requireAuth = ref(false)
  const description = ref('')
  const publication = ref<'offline' | 'hidden' | 'published'>('offline')
  const loading = ref(true)
  const saving = ref(false)
  const preview = ref(false)
  const result = ref<'saved' | 'failed' | null>(null)
  const dirty = computed(
    () => saved.value && (saved.value.auth !== requireAuth.value || saved.value.note !== description.value),
  )
  const feedback = computed(() => {
    if (result.value === 'failed') return t(prefix + 'saveError')
    if (dirty.value) return t(prefix + 'changed')
    return result.value === 'saved' ? t('common.saved') : ''
  })

  function receive(data: SystemSettings) {
    requireAuth.value = Boolean(data.model_plaza_require_auth)
    description.value = data.model_plaza_description ?? ''
    saved.value = { auth: requireAuth.value, note: description.value }
    publication.value = !data.model_plaza_enabled
      ? 'offline'
      : data.model_plaza_user_visible
        ? 'published'
        : 'hidden'
  }

  function onInput(event: Event) {
    description.value = (event.target as HTMLTextAreaElement).value
  }

  async function load() {
    loading.value = true
    try {
      receive(await settingsAPI.getSettings({ force: true }))
    } catch {
      saved.value = undefined
    } finally {
      loading.value = false
    }
  }

  async function save() {
    if (!saved.value || saving.value || !dirty.value) return
    const patch: UpdateSettingsRequest = {}
    if (requireAuth.value !== saved.value.auth) patch.model_plaza_require_auth = requireAuth.value
    if (description.value !== saved.value.note) patch.model_plaza_description = description.value
    saving.value = true
    result.value = null
    try {
      receive(await settingsAPI.updateSettings(patch))
      result.value = 'saved'
    } catch {
      result.value = 'failed'
      return
    } finally {
      saving.value = false
    }
    await app.fetchPublicSettings(true)
  }
  onMounted(load)

  const $ = ui.bindings({
    buttonVariants,
    t,
    loading,
    prefix,
    load,
    saved,
    save,
    publication,
    saving,
    requireAuth,
    preview,
    description,
    onInput,
    feedback,
    dirty,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-84427e14d': '',
        slots: {
          'header-actions': () => (
            <RouterLink
              {...ui.props({
                'data-s-84427e14d': '',
                to: '/admin/settings/features',
                className: $.buttonVariants({
                  variant: 'outline',
                  size: 'sm',
                }),
              })}
            >
              {ui.text($.t('admin.settings.usageGuide.manageFeature'))}
            </RouterLink>
          ),
        },
      })}
    >
      {$.loading ? (
        <LoadingState {...ui.props({ 'data-s-84427e14d': '', variant: 'page' })} />
      ) : !$.saved ? (
        <div data-s-84427e14d="" className="plaza-failure" role="alert">
          {ui.text($.t($.prefix + 'loadError'))}{' '}
          {
            <LiquidButton {...ui.props({ 'data-s-84427e14d': '', variant: 'outline', onClick: $.load })}>
              {ui.text($.t('common.retry'))}
            </LiquidButton>
          }
        </div>
      ) : (
        <form
          {...ui.dom({
            'data-s-84427e14d': '',
            className: 'plaza-form',
            onSubmit: ui.event(['prevent'], $.save),
          })}
        >
          {
            <LiquidCard {...ui.props({ 'data-s-84427e14d': '', className: 'plaza-section' })}>
              {
                <section data-s-84427e14d="" aria-labelledby="plaza-access">
                  {
                    <header data-s-84427e14d="">
                      {
                        <h2 data-s-84427e14d="" id="plaza-access">
                          {ui.text($.t($.prefix + 'access'))}
                        </h2>
                      }
                      {
                        <span data-s-84427e14d="" className="publication">
                          {ui.text($.t($.prefix + $.publication))}
                        </span>
                      }
                    </header>
                  }
                  {
                    <div data-s-84427e14d="" className="access-row">
                      {
                        <div data-s-84427e14d="">
                          {
                            <label data-s-84427e14d="" htmlFor="plaza-auth">
                              {ui.text($.t($.prefix + 'requireAuth'))}
                            </label>
                          }
                          {
                            <p data-s-84427e14d="" id="plaza-auth-hint">
                              {ui.text($.t($.prefix + 'loginHint'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <Toggle
                          {...ui.props({
                            'data-s-84427e14d': '',
                            id: 'plaza-auth',
                            'aria-label': $.t($.prefix + 'requireAuth'),
                            'aria-describedby': 'plaza-auth-hint',
                            disabled: $.saving,
                            modelValue: $.requireAuth,
                            onUpdateModelValue: ($next: any) => {
                              $.requireAuth = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </section>
              }
            </LiquidCard>
          }
          {
            <LiquidCard {...ui.props({ 'data-s-84427e14d': '', className: 'plaza-section' })}>
              {
                <section data-s-84427e14d="" aria-labelledby="plaza-note">
                  {
                    <header data-s-84427e14d="">
                      {
                        <h2 data-s-84427e14d="" id="plaza-note">
                          {ui.text($.t($.prefix + 'priceDescription'))}
                        </h2>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-84427e14d': '',
                            type: 'button',
                            size: 'sm',
                            variant: 'outline',
                            'aria-pressed': $.preview,
                            'aria-controls': 'note-content',
                            onClick: () => {
                              $.preview = !$.preview
                            },
                          })}
                        >
                          {ui.text($.t($.prefix + ($.preview ? 'edit' : 'preview')))}
                        </LiquidButton>
                      }
                    </header>
                  }
                  {
                    <p data-s-84427e14d="" id="note-hint">
                      {ui.text($.t($.prefix + 'pricingHint'))}
                    </p>
                  }
                  {
                    <div data-s-84427e14d="" id="note-content">
                      {$.preview ? (
                        $.description.trim() ? (
                          <PlazaDescription
                            {...ui.props({ 'data-s-84427e14d': '', content: $.description })}
                          />
                        ) : (
                          <p data-s-84427e14d="">{ui.text($.t($.prefix + 'previewEmpty'))}</p>
                        )
                      ) : (
                        <LiquidTextField
                          {...ui.props({
                            'data-s-84427e14d': '',
                            multiline: true,
                            value: $.description,
                            disabled: $.saving,
                            rows: 6,
                            'aria-labelledby': 'plaza-note',
                            'aria-describedby': 'note-hint',
                            onInput: $.onInput,
                          })}
                        />
                      )}
                    </div>
                  }
                </section>
              }
            </LiquidCard>
          }
          {
            <footer data-s-84427e14d="">
              {
                <span data-s-84427e14d="" role="status">
                  {ui.text($.feedback)}
                </span>
              }
              {
                <LiquidButton
                  {...ui.props({ 'data-s-84427e14d': '', type: 'submit', disabled: $.saving || !$.dirty })}
                >
                  {ui.text($.t($.saving ? 'common.saving' : 'common.save'))}
                </LiquidButton>
              }
            </footer>
          }
        </form>
      )}
    </AppLayout>
  )
})
