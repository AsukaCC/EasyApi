import { readdirSync, readFileSync } from 'node:fs'
import { posix } from 'node:path'
import { fileURLToPath } from 'node:url'
import ts from 'typescript'

// Walk the application's static dependencies and the independent Vitest entry points.
const root = fileURLToPath(new URL('../src/', import.meta.url))
const files = new Set(readdirSync(root, { recursive: true })
  .map((path) => path.replaceAll('\\', '/'))
  .filter((path) => /\.(?:[jt]sx?|s?css)$/.test(path) && !path.endsWith('.d.ts')))

function references(path) {
  const source = readFileSync(root + path, 'utf8')
  if (path.endsWith('css')) {
    return Array.from(source.matchAll(/^\s*@(use|import|forward)\s+["']([^"']+)["']/gm),
      ([, kind, spec]) => kind !== 'import' && !spec.startsWith('.') ? './' + spec : spec)
  }
  const imports = []
  function visit(node) {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      if (node.moduleSpecifier) imports.push(node.moduleSpecifier.text)
    } else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)) {
      imports.push(node.argument.literal.text)
    } else if (ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword) {
      if (ts.isStringLiteralLike(node.arguments[0])) imports.push(node.arguments[0].text)
    }
    ts.forEachChild(node, visit)
  }
  visit(ts.createSourceFile(path, source, ts.ScriptTarget.Latest))
  return imports
}

function resolve(path, spec) {
  const [target] = spec.split('?')
  if (!target.startsWith('.') && !target.startsWith('@/')) return
  const base = target.startsWith('@/') ? target.slice(2) : posix.join(posix.dirname(path), target)
  const partial = posix.join(posix.dirname(base), '_' + posix.basename(base) + '.scss')
  return [base, base + '.ts', base + '.tsx', base + '.js', base + '/index.ts', base + '/index.tsx',
    base + '.css', base + '.scss', partial].find((candidate) => files.has(candidate))
}

const roots = [...files].filter((path) => /(?:^|\/)__tests__\/|\.(?:spec|test)\.[jt]sx?$/.test(path))
const seen = new Set(['main.tsx', ...roots])
for (const path of seen) {
  for (const spec of references(path)) {
    const dependency = resolve(path, spec)
    if (dependency) seen.add(dependency)
  }
}
const unused = [...files].filter((path) => !seen.has(path))
if (unused.length) {
  console.error('No application or test entry point references these files:\n' + unused.join('\n'))
  process.exitCode = 1
} else {
  console.log('Source audit passed for ' + files.size + ' application and test files.')
}
