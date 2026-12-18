import AdminAffiliateRecordsTable from './AdminAffiliateRecordsTable'

import * as ui from '@/ui/view'

export default ui.view('AdminAffiliateTransfersView', [], [], [], (_ctx) => {
  return () => <AdminAffiliateRecordsTable {...ui.props({ type: 'transfers' })} />
})
