import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { parse } from 'postcss'

const css = parse(readFileSync(resolve('src/styles/generated/_component-aliases.scss'), 'utf8'))

// Read the same generated declarations as the build, including breakpoint-only rules.
export function stylesFor(target: Element | string, width?: number) {
  const classes = typeof target === 'string' ? [target] : Array.from(target.classList)
  const properties: Record<string, string> = {}
  css.walkRules(rule => {
    const parent = rule.parent
    const media = parent?.type === 'atrule' && parent.name === 'media' ? parent.params : undefined
    if (media !== (width ? `(min-width:${width}px)` : undefined)) return
    if (classes.some(name => rule.selector.includes(`.${name}`) && rule.selectors.includes(`.${name}`))) {
      rule.walkDecls(d => { properties[d.prop] = d.value })
    }
  })
  return properties
}
