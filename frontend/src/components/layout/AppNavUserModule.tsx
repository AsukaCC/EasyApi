import { useRef, useState, type ChangeEvent } from 'react'
import { observer } from 'mobx-react-lite'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@asukacc/liquid-sc/popover'
import { LiquidBadge, LiquidButton, LiquidInput, buttonVariants } from '@/components/liquid'
import { availableLocales, setLocale, useI18n } from '@/i18n'
import { useRouter } from '@/router/navigation'
import { useAppStore, useAuthStore, useOnboardingStore } from '@/stores'
import Icon from '@/components/icons/Icon'
import { sanitizeUrl } from '@/utils/url'
import { formatPoints } from '@/utils/format'
import { clearCustomBackground, hasCustomBackground, setCustomBackground } from '@/utils/customBackground'
import {
  THEME_ACCENT_PRESETS, applyResolvedThemeAccent, applyThemeAccent, clearStoredThemeAccent,
  resolveThemeAccent, setStoredThemeAccent,
} from '@/utils/themeAccent'
import './AppNavUserModule.css'

interface Props {
  compact: boolean
  drawer: boolean
  onNavigate: () => void
}

const linkClass = buttonVariants({ variant: 'ghost', size: 'sm', className: 'account-link' })
const appearanceButton = { variant: 'ghost', size: 'icon', glass: false, className: 'shrink' } as const

export default observer(function AppNavUserModule({ compact, drawer, onNavigate }: Props) {
  const auth = useAuthStore()
  const app = useAppStore()
  const tour = useOnboardingStore()
  const router = useRouter()
  const { locale, t } = useI18n()
  const [open, setOpen] = useState(false)
  const [dark, setDark] = useState(() => document.documentElement.classList.contains('dark'))
  const [accent, setAccent] = useState(() => resolveThemeAccent(app.cachedPublicSettings?.theme_accent))
  const [chooseAccent, setChooseAccent] = useState(false)
  const [custom, setCustom] = useState(hasCustomBackground)
  const [changingLanguage, setChangingLanguage] = useState(false)
  const background = useRef<HTMLInputElement>(null)
  const user = auth.user
  if (!user) return null

  const name = user.username || user.email?.split('@')[0] || t('nav.userRole')
  const docs = sanitizeUrl(app.docUrl)
  const showTour = auth.isAdmin && !auth.isSimpleMode
  const balance = formatPoints(Number(user.available_balance ?? 0) - Number(user.overdraft_amount ?? 0))
  const toggleLabel = t(dark ? 'nav.lightMode' : 'nav.darkMode')
  const close = () => {
    setOpen(false)
    setChooseAccent(false)
    onNavigate()
  }

  function openAccount(next: boolean) {
    // Tablet rail and drawer have independent triggers for the same preferences.
    if (next) {
      setDark(document.documentElement.classList.contains('dark'))
      setAccent(resolveThemeAccent(app.cachedPublicSettings?.theme_accent))
      setCustom(hasCustomBackground())
    }
    setChooseAccent(false)
    setOpen(next)
  }

  async function changeBackground(event: ChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0]
    event.currentTarget.value = ''
    if (!file) return
    try {
      await setCustomBackground(file)
      setCustom(true)
    } catch {
      app.showToast('error', t('nav.backgroundSaveFailed'))
    }
  }

  function toggleTheme() {
    document.documentElement.classList.toggle('dark', !dark)
    localStorage.setItem('theme', dark ? 'light' : 'dark')
    setDark(!dark)
  }

  async function logOut() {
    close()
    await auth.logout()
    await router.push('/login')
  }

  return (
    <Popover open={open} onOpenChange={openAccount}>
      {/* The popover tracks this button's bounds. Keep its anchor still on hover and press. */}
      <PopoverTrigger render={<LiquidButton glass={false} variant="ghost" className="account-trigger motion-safe:active:scale-100"
        aria-label={t('common.userMenu')} title={compact ? name + ' · ' + balance : undefined} />}>
        <span className="account-initials" aria-hidden="true">
          {name.slice(0, 2).toUpperCase()}
        </span>
        {!compact && <>
          <span className="flex min-w-0 flex-1 flex-col gap-0.5 text-start">
            <span className="truncate text-sm font-semibold">{name}</span>
            <span className="account-balance truncate text-xs tabular-nums">{balance}</span>
          </span>
          <Icon name="arrowsUpDown" size="sm" className="text-muted-foreground" />
        </>}
      </PopoverTrigger>
      <PopoverContent side={drawer ? 'top' : 'right'} align={drawer ? 'start' : 'end'}
        sideOffset={drawer ? 8 : 20} glass={false} className="account-popover">
        <div className="flex flex-col gap-1 px-2 pt-1">
          <div className="flex items-center gap-2">
            <PopoverTitle className="min-w-0 flex-1 truncate font-semibold" title={name}>{name}</PopoverTitle>
            <LiquidBadge size="sm" variant="outline" glass={false}>
              {t(auth.isAdmin ? 'nav.adminRole' : 'nav.userRole')}
            </LiquidBadge>
          </div>
          <span className="truncate text-xs text-muted-foreground" title={user.email}>{user.email}</span>
        </div>
        <dl className="mt-3 grid grid-cols-2 divide-x divide-border rounded-lg bg-muted/60 py-2.5 text-xs">
          <div className="min-w-0 px-3">
            <dt className="text-muted-foreground">{t('common.balance')}</dt>
            <dd className="mt-1 text-sm font-semibold wrap-anywhere tabular-nums">{balance}</dd>
          </div>
          <div className="min-w-0 px-3">
            <dt className="text-muted-foreground">{t('common.bonusBalance')}</dt>
            <dd className="mt-1 text-sm font-semibold wrap-anywhere tabular-nums">{formatPoints(user.bonus_balance ?? 0)}</dd>
          </div>
        </dl>
        <div className="mt-2 flex flex-col gap-1" role="group" aria-label={t('nav.appearance')}>
          <div className="flex items-center gap-1 ps-2 pe-1">
            <span className="me-auto shrink-0 text-sm">{t('nav.appearance')}</span>
            <LiquidButton {...appearanceButton} aria-label={toggleLabel} title={toggleLabel} onClick={toggleTheme}>
              <Icon name={dark ? 'sun' : 'moon'} size="sm" />
            </LiquidButton>
            <LiquidButton {...appearanceButton} aria-label={t('nav.themeAccent')} title={t('nav.themeAccent')}
              aria-expanded={chooseAccent} onClick={() => setChooseAccent(!chooseAccent)}>
              <span className="size-4 rounded-full" style={{ background: accent }} />
            </LiquidButton>
            <LiquidButton {...appearanceButton} aria-label={t('nav.customBackground')} title={t('nav.customBackground')}
              onClick={() => background.current?.click()}>
              <Icon name="photo" size="sm" />
            </LiquidButton>
            <LiquidInput ref={background} type="file" hidden accept="image/*" className="hidden"
              aria-label={t('nav.customBackground')} onChange={changeBackground} />
            {custom && <LiquidButton {...appearanceButton} aria-label={t('nav.resetBackground')} title={t('nav.resetBackground')}
              onClick={() => { clearCustomBackground(); setCustom(false) }}>
              <Icon name="refresh" size="sm" />
            </LiquidButton>}
          </div>
          {chooseAccent && <div className="rounded-lg bg-muted/60 p-1">
            <div className="flex flex-wrap justify-evenly">
              {THEME_ACCENT_PRESETS.map(preset => (
                <LiquidButton glass={false} key={preset.id} variant="ghost" size="icon-sm" aria-label={t('nav.' + preset.id)}
                  aria-pressed={accent === preset.value} onClick={() => {
                    setAccent(setStoredThemeAccent(preset.value))
                    applyThemeAccent(preset.value)
                    setChooseAccent(false)
                  }}>
                  <span className="grid size-5 place-items-center rounded-full" style={{ background: preset.value }}>
                    {accent === preset.value && <Icon name="check" size="xs" className="text-primary-foreground" />}
                  </span>
                </LiquidButton>
              ))}
            </div>
            <LiquidButton glass={false} variant="ghost" size="sm" className="w-full" onClick={() => {
              clearStoredThemeAccent()
              setAccent(applyResolvedThemeAccent(app.cachedPublicSettings?.theme_accent))
              setChooseAccent(false)
            }}>{t('nav.themeAccentReset')}</LiquidButton>
          </div>}
          <div className="flex flex-wrap items-center gap-1 ps-2 pe-1" role="group" aria-label={t('nav.chooseLanguage')}>
            <span className="me-auto text-sm">{t('common.language')}</span>
            {availableLocales.map(({ code, name }) => (
              <LiquidButton glass={false} variant={locale.value === code ? 'secondary' : 'ghost'} size="sm" key={code}
                disabled={changingLanguage} aria-pressed={locale.value === code} onClick={async () => {
                  if (code === locale.value) return
                  setChangingLanguage(true)
                  try { await setLocale(code) } finally { setChangingLanguage(false) }
                }}>{name}</LiquidButton>
            ))}
          </div>
        </div>
        {(docs || app.contactInfo || showTour) && <div className="account-section">
          {docs && <a href={docs} target="_blank" rel="noopener noreferrer" className={linkClass}>
            <Icon name="book" size="sm" />{t('nav.docs')}
          </a>}
          {app.contactInfo && <div className="px-2 py-1.5 text-xs text-muted-foreground">
            {t('common.contactSupport')}<p className="break-all pt-0.5 text-foreground">{app.contactInfo}</p>
          </div>}
          {showTour && <LiquidButton glass={false} variant="ghost" size="sm" className="account-link"
            onClick={() => { close(); tour.replay() }}>
            <Icon name="play" size="sm" />{t('onboarding.restartTour')}
          </LiquidButton>}
        </div>}
        <div className="account-section">
          <LiquidButton glass={false} variant="ghost" size="sm" className="account-link text-destructive" onClick={logOut}>
            <Icon name="power" size="sm" />{t('nav.logout')}
          </LiquidButton>
        </div>
      </PopoverContent>
    </Popover>
  )
})
