import { computed, onMounted, ref } from '@/ui/state'
import { useRoute } from '@/router/navigation'
import AppLayout from '@/components/layout/AppLayout'
import PlazaNavBar from '@/components/modelPlaza/PlazaNavBar'
import ModelPlazaContent from '@/components/modelPlaza/ModelPlazaContent'
import { getModelPlaza, type ModelPlazaResponse } from '@/api/modelPlaza'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import './ModelPlazaView.css'

import * as ui from '@/ui/view'

export default ui.view('ModelPlazaView', [], [], [], (_ctx) => {
  const route = useRoute()
  const appStore = useAppStore()
  const authStore = useAuthStore()

  // embedded=1 但未登录(如转发的链接)自动降级为独立形态。
  const isEmbedded = computed(() => route.query.embedded === '1' && authStore.isAuthenticated)

  const data = ref<ModelPlazaResponse | null>(null)
  const loading = ref(true)
  const loadFailed = ref(false)

  onMounted(async () => {
    // 独立形态导航条需要站点名/Logo;有 __APP_CONFIG__ 注入时同步命中缓存。
    void appStore.fetchPublicSettings()
    try {
      data.value = await getModelPlaza()
    } catch {
      loadFailed.value = true
    } finally {
      loading.value = false
    }
  })

  const $ = ui.bindings({ data, loading, loadFailed, isEmbedded })
  return () =>
    $.isEmbedded ? (
      <AppLayout {...ui.props({ 'data-s-4ab86717e': '' })}>
        {
          <ModelPlazaContent
            {...ui.props({
              'data-s-4ab86717e': '',
              response: $.data,
              loading: $.loading,
              error: $.loadFailed,
              embedded: true,
            })}
          />
        }
      </AppLayout>
    ) : (
      <div data-s-4ab86717e="" className="model-plaza-page">
        {<PlazaNavBar {...ui.props({ 'data-s-4ab86717e': '' })} />}
        {
          <main data-s-4ab86717e="" className="model-plaza-page__content">
            {
              <ModelPlazaContent
                {...ui.props({
                  'data-s-4ab86717e': '',
                  response: $.data,
                  loading: $.loading,
                  error: $.loadFailed,
                })}
              />
            }
          </main>
        }
      </div>
    )
})
