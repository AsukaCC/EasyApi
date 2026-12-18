import { onBeforeUnmount, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useNavigationLoadingState } from '@/composables/useNavigationLoading'
import './NavigationProgress.css'

import * as ui from '@/ui/view'

export default ui.view('NavigationProgress', [], [], [], (_ctx) => {
  const { isLoading } = useNavigationLoadingState()
  const { t } = useI18n()
  const visible = ref(false)
  const progress = ref(0)
  let trickleTimer: ReturnType<typeof setInterval> | undefined
  let finishTimer: ReturnType<typeof setTimeout> | undefined
  let hideTimer: ReturnType<typeof setTimeout> | undefined

  function clearTimers() {
    clearInterval(trickleTimer)
    clearTimeout(finishTimer)
    clearTimeout(hideTimer)
  }

  watch(
    isLoading,
    (loading) => {
      clearTimers()
      if (loading) {
        if (!visible.value || progress.value === 1) progress.value = 0.12
        visible.value = true
        trickleTimer = setInterval(() => {
          progress.value += (0.9 - progress.value) * 0.08
        }, 200)
      } else if (visible.value) {
        // Allow route resolution to hand off to the new page's data loading.
        finishTimer = setTimeout(() => {
          progress.value = 1
          hideTimer = setTimeout(() => {
            visible.value = false
          }, 220)
        }, 150)
      }
    },
    { immediate: true },
  )

  onBeforeUnmount(clearTimers)

  const $ = ui.bindings({ visible, t, progress })
  return () => (
    <ui.Transition {...ui.props({ 'data-s-377f11213': '', name: 'progress-fade' })}>
      {
        <div
          {...ui.dom({
            'data-s-377f11213': '',
            hidden: !$.visible,
            className: 'navigation-progress',
            role: 'progressbar',
            'aria-label': $.t('common.loading'),
          })}
        >
          {
            <div
              {...ui.dom({
                'data-s-377f11213': '',
                className: 'navigation-progress-bar',
                style: {
                  transform: `scaleX(${$.progress})`,
                },
              })}
            />
          }
        </div>
      }
    </ui.Transition>
  )
})
