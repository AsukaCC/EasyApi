import AppLayout from '@/components/layout/AppLayout'
import SupportTicketWorkspace from '@/components/support/SupportTicketWorkspace'

import * as ui from '@/ui/view'

export default ui.view('SupportTicketsView', [], [], [], (_ctx) => {
  return () => <AppLayout>{<SupportTicketWorkspace {...ui.props({ admin: true })} />}</AppLayout>
})
