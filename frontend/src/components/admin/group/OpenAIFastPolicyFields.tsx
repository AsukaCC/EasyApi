import { useI18n } from '@/i18n'
import Toggle from '@/components/common/Toggle'
import './OpenAIFastPolicyFields.css'

import * as ui from '@/ui/view'

export default ui.view(
  'OpenAIFastPolicyFields',
  ['idPrefix', 'force', 'ultrafast', 'free'],
  ['onUpdateUltrafast', 'onUpdateForce', 'onUpdateFree'],
  ['force', 'ultrafast', 'free'],
  (ctx) => {
    ctx.inputs<{
      idPrefix: string
      force: boolean
      ultrafast?: boolean
      free: boolean
    }>()

    const emit = ctx.events<{
      (event: 'update:ultrafast', value: boolean): void
      (event: 'update:force', value: boolean): void
      (event: 'update:free', value: boolean): void
    }>()

    const { t } = useI18n()

    const $ = ui.bindings({ t, emit })
    return () => (
      <section
        {...ui.dom({
          'data-s-840b28acd': '',
          className: 'openai-fast-policy',
          'aria-label': $.t('admin.groups.openaiFast.title'),
        })}
      >
        {
          <h4 data-s-840b28acd="" className="openai-fast-policy__title">
            {ui.text($.t('admin.groups.openaiFast.title'))}
          </h4>
        }
        {
          <div data-s-840b28acd="" className="openai-fast-policy__option">
            {
              <label
                {...ui.dom({
                  'data-s-840b28acd': '',
                  className: 'openai-fast-policy__label',
                  htmlFor: `${ctx.props.idPrefix}-ultrafast`,
                })}
              >
                {ui.text($.t('admin.groups.openaiFast.ultrafast'))}
              </label>
            }
            {
              <Toggle
                {...ui.props({
                  'data-s-840b28acd': '',
                  id: `${ctx.props.idPrefix}-ultrafast`,
                  modelValue: ctx.props.ultrafast ?? false,
                  'aria-label': $.t('admin.groups.openaiFast.ultrafast'),
                  onUpdateModelValue: ($event: any) => {
                    $.emit('update:ultrafast', $event)
                  },
                })}
              />
            }
          </div>
        }
        {
          <div data-s-840b28acd="" className="openai-fast-policy__option">
            {
              <div data-s-840b28acd="">
                {
                  <label
                    {...ui.dom({
                      'data-s-840b28acd': '',
                      className: 'openai-fast-policy__label',
                      htmlFor: `${ctx.props.idPrefix}-force`,
                    })}
                  >
                    {ui.text($.t('admin.groups.openaiFast.force'))}
                  </label>
                }
                {
                  <p data-s-840b28acd="" className="input-hint openai-fast-policy__hint">
                    {ui.text($.t('admin.groups.openaiFast.hint'))}
                  </p>
                }
              </div>
            }
            {
              <Toggle
                {...ui.props({
                  'data-s-840b28acd': '',
                  id: `${ctx.props.idPrefix}-force`,
                  modelValue: ctx.props.force,
                  'aria-label': $.t('admin.groups.openaiFast.force'),
                  onUpdateModelValue: ($event: any) => {
                    $.emit('update:force', $event)
                  },
                })}
              />
            }
          </div>
        }
        {
          <div data-s-840b28acd="" className="openai-fast-policy__option">
            {
              <div data-s-840b28acd="">
                {
                  <label
                    {...ui.dom({
                      'data-s-840b28acd': '',
                      className: 'openai-fast-policy__label',
                      htmlFor: `${ctx.props.idPrefix}-free`,
                    })}
                  >
                    {ui.text($.t('admin.groups.openaiFast.free'))}
                  </label>
                }
                {
                  <p data-s-840b28acd="" className="input-hint openai-fast-policy__hint">
                    {ui.text($.t('admin.groups.openaiFast.freeHint'))}
                  </p>
                }
              </div>
            }
            {
              <Toggle
                {...ui.props({
                  'data-s-840b28acd': '',
                  id: `${ctx.props.idPrefix}-free`,
                  modelValue: ctx.props.free,
                  'aria-label': $.t('admin.groups.openaiFast.free'),
                  onUpdateModelValue: ($event: any) => {
                    $.emit('update:free', $event)
                  },
                })}
              />
            }
          </div>
        }
      </section>
    )
  },
)
