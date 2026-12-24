import { useCallback, useMemo, useState } from 'react'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { RouterLink, useRoute, useRouter } from '@/router/navigation'
import { gatewayPaths } from '@/router/gateway'
import * as groups from '@/api/admin/groups'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import LoadingState from '@/components/common/LoadingState'
import Select from '@/components/common/Select'
import { LiquidButton, buttonVariants } from '@/components/liquid'
import { Confirm, LeaveGuard, useDocument, type Copy } from './form'
import { initialModels, modelError, modelPatch, type ModelForm } from './models'
import { Catalog, Mappings } from './ModelRules'

async function groupChoices() {
  const rows = await groups.getAllIncludingInactive()
  return rows.filter(g => g.platform === 'openai')
}

interface Props {
  copy: Copy
  id: string
  choose: (id: string) => void
}

function ModelEditor({ id, copy: c, selector }: Omit<Props, 'choose'> & { selector: React.ReactNode }) {
  const read = useCallback(async () => {
    const [group, candidates] = await Promise.all([
      groups.getById(id), groups.getModelsListCandidates(id, 'openai'),
    ])
    return { group, candidates }
  }, [id])
  const doc = useDocument(read)
  const [draft, setDraft] = useState<ModelForm>()
  const [tab, setTab] = useState<'mapping' | 'catalog'>('mapping')
  const [saving, setSaving] = useState(false)
  const [saved, setSaved] = useState(false)
  const [problem, setProblem] = useState('')
  const [conflict, setConflict] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const initial = useMemo(() => doc.value && initialModels(doc.value.group, doc.value.candidates), [doc.value])
  const data = draft ?? initial
  const busy = saving || doc.loading
  const dirty = !!(initial && draft && JSON.stringify(initial) !== JSON.stringify(draft))
  const reloadText = c('重新加载', 'Reload')

  function change(next?: ModelForm) {
    if (busy) return
    setDraft(next)
    if (!conflict) setProblem('')
    setSaved(false)
  }
  function reload() {
    change()
    setConflict(false)
    doc.reload()
  }
  async function commit() {
    if (!doc.value || !initial || !draft || !dirty || busy) return
    const issue = modelError(draft)
    if (issue === 'mapping') {
      setTab('mapping')
      setProblem(c('请求和目标模型不能为空或包含空格。请求模型不能重复，只有末尾可使用 *。', 'Enter unique request names and valid targets without spaces. Only request names may end in *.'))
      return
    }
    if (issue === 'empty') {
      setTab('catalog')
      setProblem(c('请至少选择一个模型，或关闭自定义展示。', 'Select at least one model or turn off the custom list.'))
      return
    }
    setProblem('')
    setSaving(true)
    try {
      const group = await groups.update(id, {
        ...modelPatch(initial, draft),
        expected_model_settings: groups.expectedModelSettings(doc.value.group),
      })
      doc.setValue({ group, candidates: doc.value.candidates })
      setDraft(undefined)
      setConflict(false)
      setSaved(true)
    } catch (error) {
      const failure = error as { status?: number; reason?: string }
      setConflict(failure.status === 409)
      setProblem(failure.status === 409
        ? c('该分组的模型配置已被修改，请重新加载。', 'This group’s model configuration has changed. Reload before saving.')
        : failure.reason === 'MODEL_RETIRED'
          ? c('目标模型已停用，请更换。', 'The target model is retired. Select another one.')
          : c('模型配置保存失败，请检查后重试。', 'Could not save model settings. Review and retry.'))
    } finally {
      setSaving(false)
    }
  }

  return (
    <AdminPageLayout table={false} slots={{
      filters: () => <>
        {selector}
        <div className="flex flex-wrap items-center gap-1">
          <LiquidButton type="button" size="sm" variant={tab === 'mapping' ? 'default' : 'ghost'}
            aria-pressed={tab === 'mapping'} onClick={() => setTab('mapping')}>{c('模型映射', 'Mappings')}</LiquidButton>
          <LiquidButton type="button" size="sm" variant={tab === 'catalog' ? 'default' : 'ghost'}
            aria-pressed={tab === 'catalog'} onClick={() => setTab('catalog')}>{c('展示列表', 'Catalog')}</LiquidButton>
        </div>
      </>,
      actions: () => <>
        <LiquidButton type="button" disabled={!dirty || busy || doc.failed || conflict} onClick={() => void commit()}>
          {saving ? c('保存中…', 'Saving…') : c('保存配置', 'Save settings')}
        </LiquidButton>
        <LiquidButton type="button" variant="outline" disabled={!dirty || busy}
          onClick={() => change()}>{c('撤销更改', 'Discard changes')}</LiquidButton>
        {saved && <span role="status" className="text-sm text-muted-foreground">{c('已保存', 'Saved')}</span>}
      </>,
    }}>
      <LeaveGuard dirty={dirty} copy={c} />
      {confirm && <Confirm copy={c} title={reloadText} action={reloadText}
        text={c('重新加载将丢弃未保存的修改。', 'Reloading discards unsaved changes.')}
        onClose={() => setConfirm(false)} onConfirm={() => { setConfirm(false); reload() }} />}
      {(doc.failed || problem) && <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-destructive">
        {doc.failed ? c('模型配置加载失败。', 'Could not load model settings.') : problem}
        {(doc.failed || conflict) && <LiquidButton variant="outline" type="button" size="sm" disabled={busy}
          onClick={() => dirty ? setConfirm(true) : reload()}>{reloadText}</LiquidButton>}
      </div>}
      {doc.loading ? <LoadingState variant="page" /> : data && !doc.failed &&
        <fieldset disabled={busy} className="min-w-0">
          {tab === 'mapping'
            ? <Mappings copy={c} rows={data.mappings} candidates={doc.value?.candidates ?? []}
                onChange={mappings => change({ ...data, mappings })} />
            : <Catalog copy={c} value={data.catalog} onChange={catalog => change({ ...data, catalog })} />}
        </fieldset>}
    </AdminPageLayout>
  )
}

function Models({ id, choose, copy: c }: Props) {
  const choices = useDocument(groupChoices)
  if (choices.loading) return <LoadingState variant="page" />
  if (choices.failed) return <div role="alert" className="flex flex-wrap items-center gap-2 text-sm text-destructive">
    {c('分组加载失败。', 'Could not load groups.')}
    <LiquidButton variant="outline" type="button" onClick={choices.reload}>{c('重试', 'Retry')}</LiquidButton>
  </div>
  if (!choices.value?.length) return <div className="flex flex-wrap items-center gap-3 text-sm">
    {c('暂无 OpenAI 分组。', 'No OpenAI groups yet.')}
    <RouterLink to="/admin/groups" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
      {c('管理分组', 'Manage groups')}
    </RouterLink>
  </div>

  const selected = id || choices.value[0].id
  const active = choices.value.find(g => g.id === selected)
  const selector = <div className="w-full sm:w-72"><Select ariaLabel={c('选择分组', 'Select group')} placeholder={c('选择分组', 'Select group')}
    className="w-full" searchable modelValue={active?.id ?? null}
    options={choices.value.map(g => ({ label: g.name + (g.status === 'inactive' ? c('（停用）', ' (disabled)') : ''), value: g.id }))}
    onUpdateModelValue={choose} /></div>
  if (!active) return <AdminPageLayout table={false} slots={{ filters: () => selector }}>
    <p role="alert" className="text-sm text-destructive">{c('该分组不可用，请重新选择。', 'This group is unavailable. Select another group.')}</p>
  </AdminPageLayout>
  return <ModelEditor key={selected} id={selected} copy={c} selector={selector} />
}

export default ui.view('GatewayModels', [], [], [], () => {
  const route = useRoute()
  const router = useRouter()
  const { locale } = useI18n()
  return () => <AppLayout>
    <Models id={String(route.query.group ?? '')} copy={(zh, en) => locale.value === 'zh' ? zh : en}
      choose={group => { void router.replace({ path: gatewayPaths.models, query: { group } }) }} />
  </AppLayout>
})
