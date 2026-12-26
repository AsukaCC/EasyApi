import { useId, useState, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidCard } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import SiteLogo from '@/components/common/SiteLogo'
import { availableLocales, setLocale, useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import './LoginLayout.css'

interface LoginLayoutProps {
  name: string
  logo: string
  children: ReactNode
  footer?: ReactNode
}

const LoginPreferences = observer(function LoginPreferences() {
  const { t, locale } = useI18n()
  const app = useAppStore()
  const [dark, setDark] = useState(() => document.documentElement.classList.contains('dark'))
  const [changing, setChanging] = useState(false)
  const other = availableLocales.find(({ code }) => code !== locale.value)
  const themeLabel = t(dark ? 'nav.lightMode' : 'nav.darkMode')

  function toggleTheme() {
    document.documentElement.classList.toggle('dark', !dark)
    localStorage.setItem('theme', dark ? 'light' : 'dark')
    setDark(!dark)
  }

  async function switchLanguage() {
    if (!other || changing) return
    setChanging(true)
    try {
      await setLocale(other.code)
    } catch {
      app.showError(t('common.languageLoadFailed'))
    } finally {
      setChanging(false)
    }
  }

  return (
    <div className="login-prefs">
      {other && (
        <LiquidButton
          type="button"
          variant="ghost"
          size="sm"
          className="gap-2 rounded-full"
          data-testid="login-locale"
          aria-label={t('common.language') + ' · ' + other.name}
          disabled={changing}
          onClick={switchLanguage}
        >
          <Icon name="globe" size="sm" />
          <span lang={other.code}>{other.name}</span>
        </LiquidButton>
      )}
      <LiquidButton
        type="button"
        variant="ghost"
        size="icon"
        className="rounded-full"
        data-testid="login-theme"
        aria-label={themeLabel}
        title={themeLabel}
        onClick={toggleTheme}
      >
        <Icon name={dark ? 'sun' : 'moon'} size="md" />
      </LiquidButton>
    </div>
  )
})

// Offsetting the curves in turn lets a crest travel through the ribbon.
const streams = Array.from({ length: 13 }, (_, index) => {
  const n = index - 6
  const duration = 10 + (index % 3) * 2
  return {
    path: `M -60 ${390 - 19 * n}
      C 84 ${422 - 19 * n} 152 ${210 + 13 * n} 332 ${210 + 13 * n}
      S 567 ${328 - 9 * n} 720 ${328 - 9 * n}
      S 970 ${435 + 13 * n} 1124 ${435 + 13 * n}
      S 1346 ${196 - 18 * n} 1500 ${258 - 18 * n}`,
    opacity: 0.56 - Math.abs(n) * 0.06,
    drift: { animationDelay: `-${index * 0.72}s` },
    pulse: index % 2 ? {
      animationDuration: `${duration}s`,
      animationDelay: `-${duration * index / 12}s`,
    } : null,
  }
})

function LoginFlow() {
  const gradient = useId()
  return (
    <svg
      className="login-visual"
      viewBox="0 0 1440 640"
      preserveAspectRatio="none"
      fill="none"
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        <linearGradient id={gradient} gradientUnits="userSpaceOnUse" x1="0" x2="1440">
          <stop stopColor="var(--flow-blue)" />
          <stop offset="24%" stopColor="var(--flow-cyan)" />
          <stop offset="70%" stopColor="var(--flow-blue)" />
          <stop offset="100%" stopColor="var(--flow-violet)" />
        </linearGradient>
      </defs>
      <g stroke={'url(#' + gradient + ')'} strokeLinecap="round">
        {streams.map(({ path, opacity, drift, pulse }) => (
          <g key={path} className="login-visual__strand" style={drift}>
            <path d={path} strokeOpacity={opacity} vectorEffect="non-scaling-stroke" />
            {pulse && (
              <g className="login-visual__pulse" style={pulse} strokeDasharray="0.1 999.9">
                <path d={path} pathLength={1000} strokeWidth={14} strokeOpacity={0.12} />
                <path d={path} pathLength={1000} strokeWidth={1.8} strokeOpacity={0.55} strokeDasharray="0 988 12 0" />
                <path d={path} pathLength={1000} strokeWidth={5} />
              </g>
            )}
          </g>
        ))}
      </g>
    </svg>
  )
}

export default observer(function LoginLayout({ name, logo, children, footer }: LoginLayoutProps) {
  const { t } = useI18n()
  return (
    <main className="login-shell">
      <LoginFlow />
      <header className="login-header">
        <div className="flex min-w-0 items-center gap-2.5">
          <SiteLogo src={logo} className="size-9 sm:size-10" customClassName="rounded-xl" />
          <h1 className="min-w-0 truncate text-lg font-bold text-foreground sm:text-xl" title={name}>{name}</h1>
        </div>
        <LoginPreferences />
      </header>
      <LiquidCard glass={false} className="login-card min-w-0 ring-0">
        {children}
        {footer && <div className="text-center text-sm text-muted-foreground">{footer}</div>}
      </LiquidCard>
      <footer className="login-footer text-center text-xs leading-relaxed text-muted-foreground wrap-anywhere">
        © {new Date().getFullYear()} {name}. {t('home.footer.allRightsReserved')}
      </footer>
    </main>
  )
})
