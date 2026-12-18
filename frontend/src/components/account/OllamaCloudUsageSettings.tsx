import type { Account } from '@/types'
import OllamaCloudUsageCell from './OllamaCloudUsageCell'

import * as ui from '@/ui/view'

export default ui.view('OllamaCloudUsageSettings', ['account'], [], [], (ctx) => {
  // Compatibility surface for archived snapshots, with no editable session.
  ctx.inputs<{ account: Account }>()

  return () => <OllamaCloudUsageCell {...ui.props({ account: ctx.props.account })} />
})
