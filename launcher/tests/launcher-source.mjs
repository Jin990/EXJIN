import { readdirSync, readFileSync } from 'node:fs'
import ts from 'typescript'

// Keep each node attached to its own source file for getText() and parent traversal.
const root = new URL('../src/', import.meta.url)
export const modules = readdirSync(root, { recursive: true })
  .map(path => path.replaceAll('\\', '/'))
  .filter(path => path.endsWith('.ts') && !path.startsWith('locales/'))
  .sort()
  .map(path => ts.createSourceFile(path, readFileSync(new URL(path, root), 'utf8'), ts.ScriptTarget.Latest, true))
export const statements = modules.flatMap(file => [...file.statements])

// VM fixtures extract functions instead of importing their modules. Include the
// actual pure dependencies of extracted code, not mocks or duplicated logic.
const pureDependencies = [
  ['exjin/quality-inheritance.ts', /\b(?:INHERITED_QUALITY_KEYS|qualityResetChanges|isInheritedQualityKey|inheritedQualityNote)\b/],
  ['exjin/foreground-refresh.ts', /\b(?:createForegroundRefresh|shouldPollSettings|settingsReadStillCurrent)\b/],
  ['exjin/premium-layout.ts', /\bmemoryBudgetBar\b/],
]

// The VM fixtures supply both mutable state and redraw callbacks on their global object.
export function launcherScript(source) {
  const dependencies = pureDependencies.filter(([, uses]) => uses.test(source))
    .map(([path]) => modules.find(file => file.fileName === path).statements
      .filter(node => !ts.isImportDeclaration(node))
      .map(node => node.getText().replace(/^export /, '')).join('\n')).join('\n')
  return ts.transpileModule('const state = globalThis, views = globalThis\n' + dependencies + '\n' + source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
  }).outputText
}
