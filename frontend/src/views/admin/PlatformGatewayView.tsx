import Select from '@/components/common/Select'
import { useEffect, useState, type ReactNode } from 'react'
import * as ui from '@/ui/view'
import { useRoute, useRouter } from '@/router/navigation'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import PlatformIcon from '@/components/common/PlatformIcon'
import { weeklyResetOptions } from '@/components/account/openaiResetCredit'
import Icon from '@/components/icons/Icon'
import LoadingState from '@/components/common/LoadingState'
import { LiquidButton, LiquidCard, LiquidInput, LiquidSwitch } from '@/components/liquid'
import { detectRequestLocation, readUpstream, saveUpstream, type OpenAIUpstream, type PrivacyRule } from '@/api/admin/platformGateway'

type Fields<T> = { [K in keyof OpenAIUpstream]: OpenAIUpstream[K] extends T ? K : never }[keyof OpenAIUpstream]
type Copy = (zh: string, en: string) => string

const fieldClass = 'grid min-w-0 content-start gap-1.5 text-sm'
const twoColumns = 'grid min-w-0 gap-4 sm:grid-cols-2'
const privacyFields = ['metadata', 'client_metadata', 'user', 'safety_identifier', 'prompt_cache_key', 'request_country']

function Section({ title, action, wide, children }: {
  title: string, action?: ReactNode, wide?: boolean, children?: ReactNode
}) {
  return (
    <LiquidCard glass={false} className={'min-w-0 gap-4 p-5 ' + (wide ? 'xl:col-span-2' : '')}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </LiquidCard>
  )
}

function RuleEditor({ rules, update, copy }: { rules: PrivacyRule[], update: (rules: PrivacyRule[]) => void, copy: Copy }) {
  function change(index: number, patch: Partial<PrivacyRule>) {
    update(rules.map((rule, i) => i === index ? { ...rule, ...patch } : rule))
  }

  return (
    <div className="grid gap-3">
      {rules.map((rule, index) => (
        <div key={index} className="flex flex-wrap items-center gap-2 border-t border-border pt-3">
          <LiquidSwitch checked={rule.enabled} aria-label={copy('启用规则', 'Enable rule')}
            onCheckedChange={enabled => change(index, { enabled })} />
          <Select searchable={false} ariaLabel={copy('字段', 'Field')} className="min-w-40 flex-1" modelValue={rule.field}
            options={privacyFields.map(value => ({ value, label: value }))}
            onUpdateModelValue={(field: string) => change(index, { field, action: 'remove', value: '' })} />
          <Select searchable={false} ariaLabel={copy('操作', 'Action')} className="w-36" modelValue={rule.action}
            options={[
              { value: 'remove', label: copy('移除字段', 'Remove field') },
              { value: 'block', label: copy('拦截请求', 'Block request') },
              ...(!rule.field.endsWith('metadata') ? [{ value: 'replace', label: copy('替换值', 'Replace value') }] : []),
            ]}
            onUpdateModelValue={(action: string) => change(index, { action, value: '' })} />
          {rule.action === 'replace' && <LiquidInput aria-label={copy('替换值', 'Replacement')}
            className="min-w-32 flex-1" maxLength={256} value={rule.value}
            onChange={event => change(index, { value: event.currentTarget.value })} />}
          <LiquidButton type="button" variant="ghost" disabled={index === 0} onClick={() => {
            const next = rules.slice()
            next.splice(index - 1, 0, ...next.splice(index, 1))
            update(next)
          }}>{copy('上移', 'Move up')}</LiquidButton>
          <LiquidButton type="button" variant="ghost" className="text-destructive"
            onClick={() => update(rules.filter((_, i) => i !== index))}>{copy('删除', 'Delete')}</LiquidButton>
        </div>
      ))}
      <LiquidButton type="button" variant="outline" className="justify-self-start" disabled={rules.length >= 64}
        onClick={() => update([...rules, { enabled: true, field: 'metadata', action: 'remove', value: '' }])}>
        {copy('添加规则', 'Add rule')}
      </LiquidButton>
    </div>
  )
}

function OpenAISettings({ copy, back }: { copy: Copy, back: () => void }) {
  const [saved, setSaved] = useState<OpenAIUpstream>()
  const [draft, setDraft] = useState<OpenAIUpstream>()
  const [busy, setBusy] = useState(true)
  const [detecting, setDetecting] = useState(false)
  const [locationNotice, setLocationNotice] = useState('')
  const [error, setError] = useState('')
  const [success, setSuccess] = useState(false)
  const [reload, setReload] = useState(0)

  useEffect(() => {
    let active = true
    setBusy(true)
    setError('')
    readUpstream().then(data => {
      if (active) {
        setSaved(data)
        setDraft(data)
      }
    }).catch(() => {
      if (active) setError(copy('读取网关配置失败', 'Could not load gateway settings'))
    }).finally(() => { if (active) setBusy(false) })
    return () => { active = false }
  }, [reload])

  const dirty = JSON.stringify(draft) !== JSON.stringify(saved)
  function change(patch: Partial<OpenAIUpstream>) {
    if (['location_enabled', 'country', 'region', 'city', 'timezone'].some(key => key in patch)) {
      setLocationNotice('')
    }
    setDraft(previous => previous && { ...previous, ...patch })
    setError('')
    setSuccess(false)
  }

  async function locate() {
    if (busy || detecting) return
    setDetecting(true)
    setLocationNotice('')
    const failed = copy('无法获取网关出口位置，请重试或手动填写。', 'Could not locate the gateway. Retry or enter the location manually.')
    try {
      const result = await detectRequestLocation()
      if (result.status === 'detected') {
        change({ ...result.location, location_enabled: true })
        setLocationNotice(copy('已填入网关出口位置。', 'Gateway location filled in.'))
      } else if (result.status === 'conflict') {
        setLocationNotice(copy('IPv4 和 IPv6 出口时区不同，请手动填写。', 'IPv4 and IPv6 exit time zones differ. Enter the location manually.'))
      } else {
        setLocationNotice(failed)
      }
    } catch {
      setLocationNotice(failed)
    } finally {
      setDetecting(false)
    }
  }

  async function save() {
    if (!draft || busy || detecting || !dirty) return
    setBusy(true)
    setLocationNotice('')
    setError('')
    try {
      const data = await saveUpstream(draft)
      setDraft(data)
      setSaved(data)
      setSuccess(true)
    } catch (reason) {
      const failure = reason as { status?: number, message?: string }
      setError(failure.status === 409
        ? copy('配置已被其他管理员更新，请重新加载。', 'Settings have changed. Reload before saving.')
        : failure.message || copy('保存失败', 'Save failed'))
    } finally {
      setBusy(false)
    }
  }

  function textField(key: Fields<string>, title: string, placeholder = '', required = false) {
    const country = key === 'country' || key === 'custom_country'
    return (
      <label className={fieldClass}>
        {title}
        <LiquidInput value={draft?.[key] ?? ''} required={required} placeholder={placeholder} autoComplete="off"
          maxLength={country ? 2 : 256} pattern={country ? '[A-Z]{2}' : undefined}
          onChange={event => change({ [key]: country ? event.currentTarget.value.toUpperCase() : event.currentTarget.value })} />
      </label>
    )
  }

  function numberField(key: Fields<number>, title: string, max = 86400000, min = 0) {
    return (
      <label className={fieldClass}>
        {title}
        <LiquidInput type="number" min={min} max={max} step={1} required value={draft?.[key] ?? ''}
          onChange={event => change({ [key]: event.currentTarget.value === '' ? undefined : event.currentTarget.valueAsNumber })} />
      </label>
    )
  }

  function toggle(key: Fields<boolean>, title: string) {
    return (
      <label className="flex items-center gap-2 text-sm">
        <LiquidSwitch checked={draft?.[key] ?? false} onCheckedChange={checked => change({ [key]: checked })} />
        {title}
      </label>
    )
  }

  return (
    <form onSubmit={event => { event.preventDefault(); void save() }}>
      <AdminPageLayout table={false} slots={{
        filters: () => (
          <>
            <LiquidButton type="button" variant="ghost" disabled={busy} onClick={back}>
              {copy('返回平台列表', 'All platforms')}
            </LiquidButton>
            <span className="flex items-center gap-2 text-sm font-semibold"><PlatformIcon platform="openai" size="sm" />OpenAI</span>
          </>
        ),
        actions: () => (
          <>
            <LiquidButton type="submit" disabled={busy || detecting || !dirty}>{copy('保存配置', 'Save settings')}</LiquidButton>
            <LiquidButton type="button" variant="outline" disabled={busy || detecting || !dirty}
              onClick={() => { setDraft(saved); setError(''); setLocationNotice('') }}>{copy('撤销更改', 'Discard changes')}</LiquidButton>
            {error && <LiquidButton type="button" variant="outline" disabled={busy || detecting}
              onClick={() => setReload(reload + 1)}>{copy('重新加载', 'Reload')}</LiquidButton>}
            {success && <span role="status" className="text-sm text-muted-foreground">{copy('已保存', 'Saved')}</span>}
          </>
        ),
      }}>
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      {!draft && busy && <LoadingState />}
      {draft && <fieldset disabled={busy} className="grid min-w-0 gap-4 xl:grid-cols-2">
        <Section title={copy('上游请求身份', 'Upstream request identity')} wide>
          <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
            <div className={fieldClass}>
              {copy('身份来源', 'Identity source')}
              <Select searchable={false} ariaLabel={copy('身份来源', 'Identity source')} modelValue={draft.identity} className="w-full"
                onUpdateModelValue={(identity: string) => change({ identity })} options={[
                  { value: 'inherit', label: copy('沿用账号配置', 'Account settings') },
                  { value: 'passthrough', label: copy('透传客户端', 'Client passthrough') },
                  { value: 'custom', label: copy('自定义', 'Custom') },
                ]} />
            </div>
            {draft.identity === 'custom' && <>
              {textField('user_agent', 'User-Agent', '', true)}
              {textField('originator', 'Originator')}
              {textField('version', copy('客户端版本', 'Client version'))}
            </>}
          </div>
        </Section>
        <Section title={copy('请求位置覆盖', 'Request location')} action={
          <fieldset className="flex flex-wrap items-center gap-3" disabled={detecting}>
            <LiquidButton type="button" size="sm" variant="outline" disabled={busy || detecting}
              aria-busy={detecting} onClick={() => void locate()}>
              <Icon name={detecting ? 'refresh' : 'globe'} size="sm" />
              {detecting ? copy('定位中…', 'Locating…') : copy('定位', 'Detect location')}
            </LiquidButton>
            {toggle('location_enabled', copy('启用位置覆盖', 'Override location'))}
          </fieldset>
        }>
          <fieldset disabled={detecting || !draft.location_enabled} className={twoColumns}>
            {textField('country', copy('国家代码', 'Country'), 'US', true)}
            {textField('region', copy('地区', 'Region'))}
            {textField('city', copy('城市', 'City'))}
            {textField('timezone', copy('时区', 'Time zone'), 'Asia/Shanghai')}
          </fieldset>
          {locationNotice && <p role="status" className="text-sm text-muted-foreground">{locationNotice}</p>}
        </Section>
        <Section title={copy('OpenAI 请求选项', 'OpenAI request options')}>
          <div className={twoColumns}>
            <div className={fieldClass}>
              {copy('请求国家', 'Request country')}
              <Select searchable={false} className="w-full" ariaLabel={copy('请求国家', 'Request country')} modelValue={draft.country_mode}
                onUpdateModelValue={(country_mode: string) => change({ country_mode })} options={[
                  { value: 'follow_location', label: copy('跟随请求位置', 'Follow location') },
                  { value: 'default', label: copy('上游默认', 'Upstream default') },
                  { value: 'passthrough', label: copy('透传', 'Passthrough') },
                  { value: 'custom', label: copy('自定义', 'Custom') },
                ]} />
            </div>
            {draft.country_mode === 'custom' && textField('custom_country', copy('自定义国家代码', 'Custom country'), 'US', true)}
            {textField('residency', copy('数据驻留区域', 'Data residency'))}
            {textField('routing_override', copy('账号路由覆盖', 'Account routing override'))}
          </div>
        </Section>
        <Section title={copy('WebSocket 连接池', 'WebSocket pool')} wide>
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            {numberField('max_age_ms', copy('连接最长存活时间（ms）', 'Maximum age (ms)'), 86400000, 1)}
            {numberField('idle_timeout_ms', copy('空闲超时（ms）', 'Idle timeout (ms)'))}
            {numberField('stream_idle_ms', copy('流式空闲超时（ms）', 'Stream idle timeout (ms)'))}
            {numberField('dial_timeout_ms', copy('建连超时（ms）', 'Dial timeout (ms)'))}
          </div>
          <p className="text-xs text-muted-foreground">{copy('超时填 0 沿用部署设置。', 'Use 0 for deployment timeout defaults.')}</p>
        </Section>
        <Section title={copy('Guardian 自动审核', 'Guardian review')}>
          {toggle('guardian_review', copy('OAuth 审核请求使用 codex-auto-review', 'Use codex-auto-review for OAuth reviewer requests'))}
        </Section>
        <Section title={copy('额度重置卡', 'Quota reset credits')}>
          {numberField('reset_lead_minutes', copy('到期前优先使用（分钟，0 关闭）', 'Use before expiry first (minutes, 0 off)'), 10080)}
          {toggle('reset_weekly', copy('周额度不足时使用', 'Use when weekly quota is low'))}
          {draft.reset_weekly && <div className="grid min-w-0 gap-4 sm:grid-cols-[2fr_3fr]">
            {numberField('weekly_remaining', copy('周额度剩余上限（%）', 'Weekly remaining threshold (%)'), 100)}
            <div className={fieldClass}>
              {copy('7d 自然重置剩余时间（天数）', 'Days until weekly reset')}
              <Select searchable={false} className="w-full min-w-0"
                ariaLabel={copy('7d 自然重置剩余时间（天数）', 'Days until weekly reset')}
                modelValue={String(draft.weekly_min_reset_days ?? 0)}
                options={weeklyResetOptions(copy)}
                onUpdateModelValue={(value: string) => change({ weekly_min_reset_days: Number(value) })} />
            </div>
          </div>}
          <p className="text-xs text-muted-foreground">{copy('仅对已开启自动重置的账号生效。', 'Applies to accounts with automatic resets enabled.')}</p>
        </Section>
        <Section title={copy('账号预热', 'Account warmup')} action={toggle('warmup_enabled', copy('启用预热', 'Enable warmup'))}>
          <fieldset disabled={!draft.warmup_enabled} className={twoColumns}>
            {textField('warmup_cron', copy('Cron 表达式（五段）', 'Cron (five fields)'), '0 8 * * *', true)}
            {textField('warmup_model', copy('预热模型', 'Warmup model'), '', true)}
          </fieldset>
          {draft.warmup_enabled && <p className="text-xs text-muted-foreground">{copy('预热会消耗可调度 OAuth 主账号的上游额度。', 'Warmup uses quota on schedulable OAuth parent accounts.')}</p>}
        </Section>
        <Section title={copy('客户端版本限制', 'Client version limits')}>
          <div className={twoColumns}>
            {textField('min_desktop', copy('Codex 桌面端最低版本', 'Minimum Codex desktop version'), '0.0.0')}
            {textField('min_cli', copy('Codex CLI 最低版本', 'Minimum Codex CLI version'), '0.0.0')}
          </div>
        </Section>
        <Section title={copy('请求隐私规则', 'Request privacy rules')} wide action={toggle('privacy_enabled', copy('启用规则', 'Enable rules'))}>
          <RuleEditor rules={draft.rules} update={rules => change({ rules })} copy={copy} />
        </Section>
      </fieldset>}
      </AdminPageLayout>
    </form>
  )
}

export default ui.view('PlatformGatewayView', [], [], [], () => {
  const route = useRoute()
  const router = useRouter()
  const { locale } = useI18n()
  return () => {
    const chinese = locale.value === 'zh'
    const copy: Copy = (zh, en) => chinese ? zh : en
    const path = '/admin/platform-gateway'
    return (
      <AppLayout>
        {route.query.provider === 'openai'
          ? <OpenAISettings copy={copy} back={() => void router.push(path)} />
          : <AdminPageLayout table={false}>
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                <LiquidButton variant="outline" className="h-auto justify-start gap-3 rounded-xl p-5 text-base"
                  onClick={() => void router.push({ path, query: { provider: 'openai' } })}>
                  <PlatformIcon platform="openai" size="lg" />
                  OpenAI
                  <span className="ml-auto text-sm text-muted-foreground">{copy('配置', 'Configure')} →</span>
                </LiquidButton>
              </div>
            </AdminPageLayout>}
      </AppLayout>
    )
  }
})
