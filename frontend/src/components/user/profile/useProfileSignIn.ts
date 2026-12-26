import { useRouter } from '@/router/navigation'
import { useAuthStore } from '@/stores/auth'

// Changing an identity or a TOTP factor invalidates every server session.
// Clear the matching local session before navigating, without a failing refresh.
export function useProfileSignIn() {
  const auth = useAuthStore()
  const router = useRouter()
  return async () => {
    await auth.logout()
    await router.replace('/login')
  }
}
