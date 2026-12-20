/// Component duplication guard: rejects the same non-trivial JSX block copied
/// into two or more places, where a shared component would remove the copy.
///
/// A legitimate exception is marked on the line of the JSX opening tag, or
/// directly above it, with `// component-duplication: allowed — <reason>`.

import { readdirSync, readFileSync } from "node:fs"
import { join, relative, sep } from "node:path"
import { pathToFileURL } from "node:url"
import ts from "typescript"

/// One source file fed to the detector.
export type SourceFileInput = {
  path: string
  source: string
}

/// One place a duplicated JSX block appears.
export type DuplicateOccurrence = {
  path: string
  line: number
  column: number
  preview: string
}

/// One JSX block repeated in two or more places.
export type DuplicateGroup = {
  signature: string
  elements: number
  occurrences: DuplicateOccurrence[]
}

/// Smallest JSX block worth extracting; smaller fragments are too generic and
/// usually belong to an existing primitive.
const MIN_ELEMENTS = 4

/// Roots whose repeated structure is ordinary composition of a shared
/// primitive (a form field, a settings row, a dialog footer), not duplicated
/// application markup.
const IGNORED_ROOTS: Record<string, true> = {
  AdminPageHeader: true,
  AlertDialogFooter: true,
  AlertDialogHeader: true,
  CardFooter: true,
  CardHeader: true,
  ConfirmDialog: true,
  DialogFooter: true,
  DialogHeader: true,
  Field: true,
  FormSheet: true,
  PageHeader: true,
  ResourceTable: true,
  Select: true,
  SelectContent: true,
  SettingsCard: true,
  SettingsGroup: true,
  SettingsRow: true,
  SheetFooter: true,
  SheetHeader: true,
}

const ESCAPE = /component-duplication:\s*allowed\s*[—–-]\s*\S/u

type Candidate = {
  path: string
  root: string
  signature: string
  elements: number
  start: number
  end: number
  line: number
  column: number
  preview: string
}

type Built = {
  signature: string
  elements: number
}

function normalizeClassName(value: string): string {
  return value.split(/\s+/u).filter(Boolean).sort().join(" ")
}

function attributeSignature(attr: ts.JsxAttribute, sf: ts.SourceFile): string {
  const name = attr.name.getText(sf)
  if (!attr.initializer) {
    return name
  }
  if (ts.isStringLiteral(attr.initializer)) {
    const value =
      name === "className" ? normalizeClassName(attr.initializer.text) : "str"
    return `${name}=${JSON.stringify(value)}`
  }
  return `${name}={expr}`
}

function attributesSignature(
  attributes: ts.JsxAttributes,
  sf: ts.SourceFile,
): string {
  const parts = attributes.properties
    .map((prop) =>
      ts.isJsxAttribute(prop) ? attributeSignature(prop, sf) : "...spread",
    )
    .sort()
  return parts.length > 0 ? `(${parts.join(",")})` : ""
}

function childrenSignature(
  children: readonly ts.JsxChild[],
  sf: ts.SourceFile,
): Built[] {
  const parts: Built[] = []
  for (const child of children) {
    if (ts.isJsxText(child)) {
      if (child.getText(sf).trim() !== "") {
        parts.push({ signature: "#text", elements: 0 })
      }
      continue
    }
    if (ts.isJsxExpression(child)) {
      if (child.expression) {
        parts.push({ signature: "{expr}", elements: 0 })
      }
      continue
    }
    const built = signatureOf(child, sf)
    if (built) {
      parts.push(built)
    }
  }
  return parts
}

function signatureOf(node: ts.Node, sf: ts.SourceFile): Built | undefined {
  if (ts.isJsxElement(node)) {
    const tag = node.openingElement.tagName.getText(sf)
    const attrs = attributesSignature(node.openingElement.attributes, sf)
    const children = childrenSignature(node.children, sf)
    return {
      signature: `${tag}${attrs}[${children.map((child) => child.signature).join(",")}]`,
      elements: 1 + children.reduce((sum, child) => sum + child.elements, 0),
    }
  }
  if (ts.isJsxSelfClosingElement(node)) {
    const tag = node.tagName.getText(sf)
    const attrs = attributesSignature(node.attributes, sf)
    return { signature: `${tag}${attrs}[]`, elements: 1 }
  }
  if (ts.isJsxFragment(node)) {
    const children = childrenSignature(node.children, sf)
    return {
      signature: `#fragment[${children.map((child) => child.signature).join(",")}]`,
      elements: 1 + children.reduce((sum, child) => sum + child.elements, 0),
    }
  }
  return undefined
}

function isEscaped(lines: readonly string[], line: number): boolean {
  const index = line - 1
  return (
    ESCAPE.test(lines[index] ?? "") ||
    (index > 0 && ESCAPE.test(lines[index - 1] ?? ""))
  )
}

function isNestedIn(
  candidate: Candidate,
  ranges: readonly { start: number; end: number }[],
): boolean {
  return ranges.some(
    (range) => candidate.start >= range.start && candidate.end <= range.end,
  )
}

/// Find non-trivial JSX blocks repeated in two or more places. Only the
/// outermost repeated block is reported when a nested block repeats too.
export function findComponentDuplicates(
  files: readonly SourceFileInput[],
): DuplicateGroup[] {
  const candidates: Candidate[] = []

  for (const file of files) {
    const sf = ts.createSourceFile(
      file.path,
      file.source,
      ts.ScriptTarget.Latest,
      true,
      ts.ScriptKind.TSX,
    )
    const lines = file.source.split("\n")

    function visit(node: ts.Node) {
      if (
        ts.isJsxElement(node) ||
        ts.isJsxSelfClosingElement(node) ||
        ts.isJsxFragment(node)
      ) {
        const built = signatureOf(node, sf)
        if (built && built.elements >= MIN_ELEMENTS) {
          const root = ts.isJsxElement(node)
            ? node.openingElement.tagName.getText(sf)
            : ts.isJsxSelfClosingElement(node)
              ? node.tagName.getText(sf)
              : "#fragment"
          if (IGNORED_ROOTS[root]) {
            ts.forEachChild(node, visit)
            return
          }
          const start = node.getStart(sf)
          const { line, character } = sf.getLineAndCharacterOfPosition(start)
          if (!isEscaped(lines, line + 1)) {
            candidates.push({
              path: file.path,
              root,
              signature: built.signature,
              elements: built.elements,
              start,
              end: node.getEnd(),
              line: line + 1,
              column: character + 1,
              preview: lines[line]?.trim().slice(0, 100) ?? "",
            })
          }
        }
      }
      ts.forEachChild(node, visit)
    }

    visit(sf)
  }

  const bySignature = new Map<string, Candidate[]>()
  for (const candidate of candidates) {
    const list = bySignature.get(candidate.signature)
    if (list) {
      list.push(candidate)
    } else {
      bySignature.set(candidate.signature, [candidate])
    }
  }

  const grouped = [...bySignature.entries()]
    .filter(([, list]) => list.length >= 2)
    .map(([signature, list]) => ({
      signature,
      elements: list[0].elements,
      list,
    }))
    .sort(
      (left, right) =>
        right.elements - left.elements ||
        left.signature.localeCompare(right.signature),
    )

  const covered = new Map<string, { start: number; end: number }[]>()
  const groups: DuplicateGroup[] = []

  for (const group of grouped) {
    const remaining = group.list.filter(
      (candidate) => !isNestedIn(candidate, covered.get(candidate.path) ?? []),
    )
    if (remaining.length < 2) {
      continue
    }
    for (const candidate of remaining) {
      const ranges = covered.get(candidate.path) ?? []
      ranges.push({ start: candidate.start, end: candidate.end })
      covered.set(candidate.path, ranges)
    }
    groups.push({
      signature: group.signature,
      elements: group.elements,
      occurrences: remaining
        .map((candidate) => ({
          path: candidate.path,
          line: candidate.line,
          column: candidate.column,
          preview: candidate.preview,
        }))
        .sort(
          (left, right) =>
            left.path.localeCompare(right.path) || left.line - right.line,
        ),
    })
  }

  return groups
}

const SOURCE_ROOT = join(import.meta.dirname, "..", "src")
const SKIPPED_DIRECTORIES: Record<string, true> = {
  client: true,
  reui: true,
  test: true,
}
const SKIPPED_FILES: Record<string, true> = {
  "routeTree.gen.ts": true,
}

function sourceFiles(directory: string): string[] {
  const files: string[] = []
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      if (SKIPPED_DIRECTORIES[entry.name]) continue
      files.push(...sourceFiles(join(directory, entry.name)))
      continue
    }
    if (!/\.tsx$/u.test(entry.name)) continue
    if (entry.name.includes(".test.")) continue
    if (SKIPPED_FILES[entry.name]) continue
    files.push(join(directory, entry.name))
  }
  return files
}

const isEntryPoint =
  process.argv[1] !== undefined &&
  import.meta.url === pathToFileURL(process.argv[1]).href

if (isEntryPoint) {
  const inputs = sourceFiles(SOURCE_ROOT).map((file) => ({
    path: relative(process.cwd(), file).split(sep).join("/"),
    source: readFileSync(file, "utf8"),
  }))
  const groups = findComponentDuplicates(inputs)

  if (groups.length > 0) {
    for (const group of groups) {
      const first = group.occurrences[0]
      console.error(
        `${first.path}:${first.line} [component-duplication] JSX block with ${group.elements} elements appears ${group.occurrences.length} times:`,
      )
      for (const occurrence of group.occurrences) {
        console.error(
          `  - ${occurrence.path}:${occurrence.line}:${occurrence.column}  ${occurrence.preview}`,
        )
      }
    }
    console.error(
      `\n${groups.length} duplicated JSX block(s). Extract a shared component or add // component-duplication: allowed — <reason>. See docs/agents/interface-design.md.`,
    )
    process.exit(1)
  }

  console.log("Component duplication check passed.")
}
