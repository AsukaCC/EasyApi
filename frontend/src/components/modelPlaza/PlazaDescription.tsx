import { computed } from '@/ui/state'
import { marked } from 'marked'
import DOMPurify from 'dompurify'
import './PlazaDescription.css'

import * as ui from '@/ui/view'

export default ui.view('PlazaDescription', ['content'], [], [], (ctx) => {
  const props = ctx.inputs<{ content?: string }>()
  const html = computed(() => DOMPurify.sanitize(marked.parse(props.content?.trim() || '') as string))

  const $ = ui.bindings({ html })
  return () =>
    $.html ? (
      <div
        {...ui.dom({
          'data-s-b861f82a3': '',
          className: 'plaza-description',
          dangerouslySetInnerHTML: { __html: $.html },
        })}
      />
    ) : null
})
