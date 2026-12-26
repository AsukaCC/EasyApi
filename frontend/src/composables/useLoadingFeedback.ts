import { useEffect, useState } from 'react'

// Only defer the indicator. Requests, disabled controls and aria-busy stay immediate.
export const LOADING_DELAY_MS = 160

export function useLoadingFeedback(pending: boolean) {
  const [visible, setVisible] = useState(false)
  useEffect(() => {
    if (!pending) {
      setVisible(false)
      return
    }
    const timer = setTimeout(() => setVisible(true), LOADING_DELAY_MS)
    return () => clearTimeout(timer)
  }, [pending])
  return pending && visible
}
