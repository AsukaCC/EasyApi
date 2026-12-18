import { readFileSync, readdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import path from 'node:path'
import ts from 'typescript'

const root = fileURLToPath(new URL('../src', import.meta.url))
const iconSource = readFileSync(path.join(root, 'components/icons/Icon.tsx'), 'utf8')
const ast = ts.createSourceFile('Icon.tsx', iconSource, ts.ScriptTarget.Latest, true)
const names = new Set()
function collect(node) {
  if (ts.isVariableDeclaration(node) && node.name.getText(ast) === 'icons') {
    let value = node.initializer
    while (ts.isAsExpression(value)) value = value.expression
    for (const property of value.properties) names.add(property.name.text)
  }
  ts.forEachChild(node, collect)
}
collect(ast)
const sizes = new Set(['xs', 'sm', 'md', 'lg', 'xl'])
const errors = []
let references = 0
let dynamicReferences = 0
function check(file) {
  const source = ts.createSourceFile(file, readFileSync(file,'utf8'), ts.ScriptTarget.Latest,true)
  function verify(key,node){
    if (!node || !['size','name'].includes(key)) return
    if(ts.isParenthesizedExpression(node))return verify(key,node.expression)
    if(ts.isConditionalExpression(node)){verify(key,node.whenTrue);verify(key,node.whenFalse);return}
    if(!ts.isStringLiteral(node)){dynamicReferences++;return}
    if(!(key==='name'?names:sizes).has(node.text))errors.push(path.relative(root,file)+':'+(1+source.getLineAndCharacterOfPosition(node.getStart()).line)+' unknown '+key+' '+node.text)
  }
  function visit(node) {
    if ((ts.isJsxOpeningElement(node)||ts.isJsxSelfClosingElement(node)) && node.tagName.getText(source)==='Icon') {
      references++
      for (const attr of node.attributes.properties) {
        if(ts.isJsxAttribute(attr)) verify(attr.name.getText(source),attr.initializer && ts.isJsxExpression(attr.initializer)?attr.initializer.expression:attr.initializer)
        if(ts.isJsxSpreadAttribute(attr)&&ts.isCallExpression(attr.expression))for(const arg of attr.expression.arguments)if(ts.isObjectLiteralExpression(arg))for(const prop of arg.properties)if(ts.isPropertyAssignment(prop))verify(prop.name.text,prop.initializer)
      }
    }
    ts.forEachChild(node,visit)
  }
  visit(source)
}
function walk(directory) {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const file = path.join(directory, entry.name)
    if (entry.isDirectory()) walk(file)
    else if (entry.name.endsWith('.tsx')) check(file)
  }
}
walk(root)
if (errors.length) { console.error(errors.join('\n')); process.exitCode = 1 }
else console.log(`Icon audit passed: ${names.size} icons, ${references} references (${dynamicReferences} dynamic).`)
