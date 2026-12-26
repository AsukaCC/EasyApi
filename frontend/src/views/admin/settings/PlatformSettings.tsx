import { useId, type ComponentProps, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import type { SystemSettings } from '@/api/admin/settings'
import ImageUpload from '@/components/common/ImageUpload'
import SiteLogo from '@/components/common/SiteLogo'
import Icon from '@/components/icons/Icon'
import { LiquidButton, LiquidCard, LiquidInput, LiquidLabel, LiquidSwitch, LiquidTextarea } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { siteDisplayName } from '@/utils/siteName'
import { normalizeThemeAccent, THEME_ACCENT_PRESETS } from '@/utils/themeAccent'

type PlatformForm = Pick<SystemSettings,
  | 'site_name' | 'site_logo' | 'site_subtitle' | 'theme_accent' | 'backend_mode_enabled'
  | 'contact_info' | 'api_base_url' | 'doc_url' | 'home_content' | 'compact_home_enabled'
  | 'hide_ccs_import_button' | 'table_default_page_size' | 'custom_endpoints'
>

interface PlatformProps {
  form: PlatformForm
  topic: string
  pageSizes: string
  onPageSizesChange: (value: string) => void
  onEdit: () => void
}

const columns = 'grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,26rem),1fr))] gap-4'
const pair = 'grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,12rem),1fr))] gap-4'
const muted = 'text-xs leading-relaxed text-muted-foreground'

function Panel({ icon, title, action, children }: {
  icon: ComponentProps<typeof Icon>['name']
  title: string
  action?: ReactNode
  children: ReactNode
}) {
  return (
    <LiquidCard glass={false} className="min-w-0 gap-5 p-4 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 text-base font-semibold">
          <Icon name={icon} size="md" className="text-primary" strokeWidth={1.8} />
          {title}
        </h2>
        {action}
      </div>
      {children}
    </LiquidCard>
  )
}

function Field({ label, value, onChange, ...props }: {
  label: string
  value: string | number
  onChange: (value: string) => void
  type?: 'text' | 'url' | 'number'
  placeholder?: string
  min?: number
  max?: number
}) {
  const id = useId()
  return (
    <div className="grid min-w-0 gap-1.5">
      <LiquidLabel htmlFor={id}>{label}</LiquidLabel>
      <LiquidInput id={id} {...props} className="min-w-0" value={value}
        onChange={event => onChange(event.currentTarget.value)} />
    </div>
  )
}

function Preference({ title, hint, checked, onChange, icon }: {
  title: string
  hint?: string
  checked: boolean
  onChange: (value: boolean) => void
  icon?: ComponentProps<typeof Icon>['name']
}) {
  const hintId = useId()
  return (
    <label className="flex min-w-0 cursor-pointer items-center justify-between gap-4">
      <span className="flex min-w-0 items-center gap-3">
        {icon && <Icon name={icon} size="md" className="shrink-0 text-primary" />}
        <span className="grid min-w-0 gap-1">
          <span className="text-sm font-medium">{title}</span>
          {hint && <span id={hintId} className={muted}>{hint}</span>}
        </span>
      </span>
      <LiquidSwitch className="shrink-0" checked={checked} aria-label={title}
        aria-describedby={hint ? hintId : undefined} onCheckedChange={onChange} />
    </label>
  )
}

function AccentField({ value, onChange }: { value?: string; onChange: (value: string) => void }) {
  const { t } = useI18n()
  const color = normalizeThemeAccent(value)
  const custom = !THEME_ACCENT_PRESETS.some(item => item.value === color)
  return (
    <fieldset className="@container min-w-0">
      <legend className="mb-2 text-sm font-medium">{t('admin.settings.site.themeAccent')}</legend>
      <div className="flex flex-wrap items-center gap-2 @min-[22rem]:gap-x-4">
        <div className="flex flex-wrap items-center @min-[18rem]:gap-1">
          {THEME_ACCENT_PRESETS.map(preset => {
            const selected = preset.value === color
            const name = t('admin.settings.site.colors.' + preset.id)
            return (
              <LiquidButton key={preset.id} type="button" variant="ghost" size="icon-sm"
                className="size-8 rounded-full p-1" aria-label={name} aria-pressed={selected} title={name}
                onClick={() => onChange(preset.value)}>
                <span className={`grid size-6 place-items-center rounded-full ${selected ? 'ring-2 ring-offset-2 ring-offset-card' : ''}`}
                  style={{ backgroundColor: preset.value, color: preset.value }}>
                  {selected && <Icon name="check" size="sm" strokeWidth={2.5} className="text-white" />}
                </span>
              </LiquidButton>
            )
          })}
        </div>
        <label title={t('admin.settings.site.themeAccentCustom')}
          className={`relative flex h-8 cursor-pointer items-center gap-2 rounded-lg border bg-background/40 px-2 font-mono text-xs uppercase focus-within:ring-2 focus-within:ring-ring ${custom ? 'border-primary' : 'border-border'}`}>
          <span className="size-3 rounded-sm ring-1 ring-border" style={{ backgroundColor: color }} />
          <span className="hidden @min-[22rem]:inline">{color}</span>
          <span className="hidden @min-[18rem]:inline-flex"><Icon name="edit" size="sm" /></span>
          <LiquidInput type="color" value={color} aria-label={t('admin.settings.site.themeAccentCustom')}
            className="absolute inset-0 size-full cursor-pointer opacity-0"
            onChange={event => onChange(event.currentTarget.value)} />
        </label>
      </div>
    </fieldset>
  )
}

export default observer(function PlatformSettings({ form, topic, pageSizes, onPageSizesChange, onEdit }: PlatformProps) {
  const { t } = useI18n()
  const text = (key: string) => t('admin.settings.site.' + key)
  const contentId = useId()
  function change(patch: Partial<PlatformForm>) {
    Object.assign(form, patch)
    onEdit()
  }

  return (
    <div className="grid min-w-0 gap-4">
      <div hidden={topic !== 'site'}>
        <div className={columns}>
          <Panel icon="photo" title={text('sections.branding.title')}>
            <ImageUpload modelValue={form.site_logo} onUpdateModelValue={site_logo => change({ site_logo })}
              preview={
                <div className="grid size-16 shrink-0 place-items-center rounded-2xl border border-border bg-muted/50">
                  <SiteLogo src={form.site_logo} alt={text('siteLogo')} className="size-11" />
                </div>
              }
              uploadLabel={text(form.site_logo ? 'replaceLogo' : 'uploadLogo')}
              removeLabel={text('restoreLogo')} hint={text('logoHint')} />
            <div className="@container">
              <div className="grid min-w-0 gap-4 @min-[26rem]:grid-cols-[minmax(8rem,1fr)_2.3fr]">
                <Field label={text('siteName')} placeholder={text('siteNamePlaceholder')}
                  value={form.site_name === 'EasySub2api' ? siteDisplayName(form.site_name) : form.site_name}
                  onChange={site_name => change({ site_name })} />
                <Field label={text('siteSubtitle')} placeholder={text('siteSubtitlePlaceholder')}
                  value={form.site_subtitle} onChange={site_subtitle => change({ site_subtitle })} />
              </div>
            </div>
            <AccentField value={form.theme_accent} onChange={theme_accent => change({ theme_accent })} />
          </Panel>
          <Panel icon="link" title={text('sections.links.title')}>
            <div className="flex flex-1 flex-col justify-between gap-5">
              <Field label={text('apiBaseUrl')} placeholder={text('apiBaseUrlPlaceholder')}
                value={form.api_base_url} onChange={api_base_url => change({ api_base_url })} />
              <Field label={text('docUrl')} type="url" placeholder={text('docUrlPlaceholder')}
                value={form.doc_url} onChange={doc_url => change({ doc_url })} />
              <Field label={text('contactInfo')} placeholder={text('contactInfoPlaceholder')}
                value={form.contact_info} onChange={contact_info => change({ contact_info })} />
            </div>
          </Panel>
        </div>
        <LiquidCard glass={false} className="mt-4 min-w-0 p-4 sm:px-5">
          <Preference icon="shield" title={text('backendMode')} hint={text('backendModeDescription')}
            checked={form.backend_mode_enabled} onChange={backend_mode_enabled => change({ backend_mode_enabled })} />
        </LiquidCard>
      </div>

      <div hidden={topic !== 'layout'}>
        <div className={columns}>
          <Panel icon="home" title={text('sections.home.title')}>
            <div className="grid gap-1.5">
              <LiquidLabel htmlFor={contentId}>{text('homeContent')}</LiquidLabel>
              <LiquidTextarea id={contentId} rows={4} value={form.home_content} className="resize-y"
                placeholder={text('homeContentPlaceholder')}
                onChange={event => change({ home_content: event.currentTarget.value })} />
              {/^https?:\/\//i.test(form.home_content.trim()) && (
                <p className={muted}>{text('homeContentIframeWarning')}</p>
              )}
            </div>
            <Preference title={text('compactHome')} hint={text('compactHomeHint')}
              checked={form.compact_home_enabled} onChange={compact_home_enabled => change({ compact_home_enabled })} />
          </Panel>
          <Panel icon="grid" title={text('sections.tables.title')}>
            <div className={pair}>
              <Field label={text('tableDefaultPageSize')} type="number" min={5} max={1000}
                value={form.table_default_page_size || ''}
                onChange={value => change({ table_default_page_size: Number(value) })} />
              <Field label={text('tablePageSizeOptions')} placeholder={text('tablePageSizeOptionsPlaceholder')}
                value={pageSizes} onChange={value => { onPageSizesChange(value); onEdit() }} />
            </div>
            <p className={muted}>{text('tablePageSizeOptionsHint')}</p>
            <div className="mt-auto">
              <Preference title={text('hideCcsImportButton')} checked={form.hide_ccs_import_button}
                onChange={hide_ccs_import_button => change({ hide_ccs_import_button })} />
            </div>
          </Panel>
        </div>
        <div className="mt-4">
          <Panel icon="server" title={text('customEndpoints.title')} action={
            <LiquidButton variant="outline" size="sm" type="button"
              onClick={() => change({ custom_endpoints: [...form.custom_endpoints, { name: '', endpoint: '', description: '' }] })}>
              <Icon name="plus" size="sm" />{text('customEndpoints.add')}
            </LiquidButton>
          }>
            {form.custom_endpoints.length === 0 && <p className={muted}>{text('customEndpoints.description')}</p>}
            {form.custom_endpoints.map((ep, index) => (
              <fieldset key={index} className="grid min-w-0 gap-3 border-t border-border pt-4 md:grid-cols-[1fr_1.5fr_1fr_auto] md:items-end">
                <legend className="sr-only">{t('admin.settings.site.customEndpoints.itemLabel', { n: index + 1 })}</legend>
                <Field label={text('customEndpoints.name')} value={ep.name}
                  placeholder={text('customEndpoints.namePlaceholder')} onChange={name => { ep.name = name; onEdit() }} />
                <Field label={text('customEndpoints.endpointUrl')} type="url" value={ep.endpoint}
                  placeholder={text('customEndpoints.endpointUrlPlaceholder')} onChange={url => { ep.endpoint = url; onEdit() }} />
                <Field label={text('customEndpoints.descriptionLabel')} value={ep.description}
                  placeholder={text('customEndpoints.descriptionPlaceholder')} onChange={desc => { ep.description = desc; onEdit() }} />
                <LiquidButton variant="ghost" type="button" className="justify-self-end text-destructive"
                  size="icon" aria-label={t('admin.settings.site.customEndpoints.remove', { n: index + 1 })}
                  onClick={() => change({ custom_endpoints: form.custom_endpoints.filter((_, i) => i !== index) })}>
                  <Icon name="trash" size="sm" />
                </LiquidButton>
              </fieldset>
            ))}
          </Panel>
        </div>
      </div>
    </div>
  )
})
