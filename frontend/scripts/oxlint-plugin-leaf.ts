/// Leaf lint rules: the interface style guard, the shared component guard,
/// and the component duplication guard, exposed as Oxlint JS plugin rules.
///
/// Each rule keeps the escape comment documented in
/// `docs/agents/interface-design.md` so a legitimate exception stays local.

import { join, relative, sep } from "node:path"
import { definePlugin, defineRule } from "@oxlint/plugins"
import type { Context, ESTree } from "@oxlint/plugins"
import {
  INTERFACE_STYLE_ESCAPE,
  INTERFACE_STYLE_RULES,
} from "./interface-style-rules.ts"

const SOURCE_ROOT = join(import.meta.dirname, "..", "src")

type LineViolation = {
  line: number
  column: number
  rule: string
}

function reportLine(
  context: Context,
  line: number,
  column: number,
  messageId: string,
  data: Record<string, string>,
): void {
  context.report({
    loc: {
      start: { line, column },
      end: { line, column: column + 1 },
    },
    messageId,
    data,
  })
}

export const interfaceStyleRule = defineRule({
  meta: {
    docs: {
      description:
        "Reject the decorative Tailwind utilities banned by docs/agents/interface-design.md.",
    },
    messages: {
      violation:
        "Interface style: {{rule}}. See docs/agents/interface-design.md.",
    },
  },
  create(context) {
    return {
      Program() {
        const lines = context.sourceCode.text.split("\n")
        lines.forEach((line, index) => {
          if (INTERFACE_STYLE_ESCAPE.test(line)) return
          const previous = index > 0 ? (lines[index - 1] ?? "") : ""
          if (INTERFACE_STYLE_ESCAPE.test(previous)) return

          for (const rule of INTERFACE_STYLE_RULES) {
            const column = line.search(rule.pattern)
            if (column === -1) continue
            reportLine(context, index + 1, column, "violation", {
              rule: rule.name,
            })
          }
        })
      },
    }
  },
})

type SharedRule = {
  name: string
  pattern: RegExp
  allowed: Record<string, true>
}

const SHARED_COMPONENT_RULES: readonly SharedRule[] = [
  {
    name: "page-level tabs",
    pattern: /from "@\/components\/ui\/tabs"|<Tabs\b/,
    allowed: { "components/ui/tabs.tsx": true },
  },
  {
    name: "raw confirmation dialog",
    pattern: /<AlertDialog\b/,
    allowed: {
      "components/interface/confirm-dialog.tsx": true,
      "components/ui/alert-dialog.tsx": true,
    },
  },
  {
    name: "raw grid column header",
    pattern: /<DataGridColumnHeader\b/,
    allowed: { "features/admin/columns.tsx": true },
  },
  {
    name: "local client paging",
    pattern:
      /(?:function|const)\s+(?:localPage|pageRules)\b|slice\(start, start \+ request\.perPage\)/,
    allowed: { "features/admin/query.ts": true },
  },
  {
    name: "raw password toggle",
    pattern: /<InputGroupAddon align="inline-end">/,
    allowed: { "components/auth/password-input.tsx": true },
  },
  {
    name: "raw error paragraph",
    pattern: /<p role="alert" className="text-sm text-destructive">/,
    allowed: { "components/interface/primitives.tsx": true },
  },
  {
    name: "raw loading paragraph",
    pattern: /<p className="text-sm text-muted-foreground">Loading<\/p>/,
    allowed: { "components/interface/primitives.tsx": true },
  },
  {
    name: "raw settings card heading",
    pattern: /<h2 className="mb-3 text-sm font-semibold">/,
    allowed: { "components/interface/primitives.tsx": true },
  },
  {
    name: "raw dynamic badge",
    pattern: /<Badge\b[^>]*variant=\{/,
    allowed: { "components/ui/badge.tsx": true },
  },
]

const FIELD_WRAPPER = /<div className="flex (?:flex-1 )?flex-col gap-1\.5">/
const LABEL_WITH_FOR = /<Label htmlFor=/
const QUERY_WRAPPER = /queryFn:\s*async\s*\(\)\s*=>\s*\{/
const RAW_QUERY_ERROR = /throw toApiError\(error\)/
const SHARED_COMPONENT_ESCAPE = /shared-components:\s*allowed\s*[—–-]\s*\S/

export const sharedComponentsRule = defineRule({
  meta: {
    docs: {
      description:
        "Reject hand-rolled copies of the shared building blocks in docs/agents/interface-design.md.",
    },
    messages: {
      violation:
        "Shared component: {{rule}}. See docs/agents/interface-design.md.",
    },
  },
  create(context) {
    return {
      Program() {
        const relativePath = relative(SOURCE_ROOT, context.filename)
          .split(sep)
          .join("/")
        const lines = context.sourceCode.text.split("\n")
        const violations: LineViolation[] = []

        function escaped(index: number): boolean {
          if (SHARED_COMPONENT_ESCAPE.test(lines[index] ?? "")) return true
          return (
            index > 0 && SHARED_COMPONENT_ESCAPE.test(lines[index - 1] ?? "")
          )
        }

        lines.forEach((line, index) => {
          if (escaped(index)) return

          for (const rule of SHARED_COMPONENT_RULES) {
            if (rule.allowed[relativePath]) continue
            const column = line.search(rule.pattern)
            if (column === -1) continue
            violations.push({ line: index + 1, column, rule: rule.name })
          }

          const fieldWrapperAllowed =
            relativePath === "features/admin/kit.tsx" ||
            relativePath === "components/interface/multi-value-input.tsx"
          if (
            !fieldWrapperAllowed &&
            FIELD_WRAPPER.test(line) &&
            lines
              .slice(index + 1, index + 4)
              .some((next) => LABEL_WITH_FOR.test(next))
          ) {
            const column = line.search(FIELD_WRAPPER)
            violations.push({
              line: index + 1,
              column: column === -1 ? 0 : column,
              rule: "raw field wrapper",
            })
          }

          if (
            relativePath !== "features/admin/kit.tsx" &&
            QUERY_WRAPPER.test(line) &&
            lines
              .slice(index + 1, index + 13)
              .some((next) => RAW_QUERY_ERROR.test(next))
          ) {
            const column = line.search(QUERY_WRAPPER)
            violations.push({
              line: index + 1,
              column: column === -1 ? 0 : column,
              rule: "raw query error wrapper",
            })
          }
        })

        for (const violation of violations) {
          reportLine(context, violation.line, violation.column, "violation", {
            rule: violation.rule,
          })
        }
      },
    }
  },
})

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

const COMPONENT_DUPLICATION_ESCAPE =
  /component-duplication:\s*allowed\s*[—–-]\s*\S/u

type Built = {
  signature: string
  elements: number
}

type SeenOccurrence = {
  path: string
  line: number
  start: number
  end: number
}

type JsxNode = ESTree.JSXElement | ESTree.JSXFragment

function jsxName(node: ESTree.JSXElementName): string {
  if (node.type === "JSXIdentifier") return node.name
  if (node.type === "JSXNamespacedName") {
    return `${node.namespace.name}:${node.name.name}`
  }
  return `${jsxName(node.object)}.${node.property.name}`
}

function attributeSignature(attribute: ESTree.JSXAttribute): string {
  const name =
    attribute.name.type === "JSXIdentifier"
      ? attribute.name.name
      : `${attribute.name.namespace.name}:${attribute.name.name.name}`
  if (!attribute.value) return name
  if (attribute.value.type === "Literal") {
    const value =
      name === "className"
        ? attribute.value.value.split(/\s+/u).filter(Boolean).sort().join(" ")
        : "str"
    return `${name}=${JSON.stringify(value)}`
  }
  return `${name}={expr}`
}

function attributesSignature(
  attributes: readonly ESTree.JSXAttributeItem[],
): string {
  const parts = attributes
    .map((attribute) =>
      attribute.type === "JSXAttribute"
        ? attributeSignature(attribute)
        : "...spread",
    )
    .sort()
  return parts.length > 0 ? `(${parts.join(",")})` : ""
}

function childrenSignature(children: readonly ESTree.JSXChild[]): Built[] {
  const parts: Built[] = []
  for (const child of children) {
    if (child.type === "JSXText") {
      if (child.value.trim() !== "") {
        parts.push({ signature: "#text", elements: 0 })
      }
      continue
    }
    if (child.type === "JSXExpressionContainer") {
      if (child.expression.type !== "JSXEmptyExpression") {
        parts.push({ signature: "{expr}", elements: 0 })
      }
      continue
    }
    if (child.type === "JSXSpreadChild") {
      parts.push({ signature: "{expr}", elements: 0 })
      continue
    }
    parts.push(signatureOf(child))
  }
  return parts
}

function signatureOf(node: JsxNode): Built {
  if (node.type === "JSXElement") {
    const tag = jsxName(node.openingElement.name)
    const attributes = attributesSignature(node.openingElement.attributes)
    const children = childrenSignature(node.children)
    return {
      signature: `${tag}${attributes}[${children.map((child) => child.signature).join(",")}]`,
      elements: 1 + children.reduce((sum, child) => sum + child.elements, 0),
    }
  }
  const children = childrenSignature(node.children)
  return {
    signature: `#fragment[${children.map((child) => child.signature).join(",")}]`,
    elements: 1 + children.reduce((sum, child) => sum + child.elements, 0),
  }
}

/// Build a fresh component duplication rule. Oxlint keeps one rule instance
/// for the whole run, so the registry of seen JSX blocks lives per instance.
export function createComponentDuplicationRule() {
  const seen = new Map<string, Map<string, SeenOccurrence>>()
  const fileSignatures = new Map<string, Set<string>>()

  return defineRule({
    meta: {
      docs: {
        description:
          "Reject the same non-trivial JSX block copied into two or more places.",
      },
      messages: {
        duplicate:
          "JSX block with {{elements}} elements duplicates {{path}}:{{line}}. Extract a shared component or add // component-duplication: allowed — <reason>. See docs/agents/interface-design.md.",
      },
    },
    create(context) {
      const lines = context.sourceCode.text.split("\n")
      const path = relative(process.cwd(), context.filename)
        .split(sep)
        .join("/")
      const covered: Array<{ start: number; end: number }> = []

      function check(node: JsxNode): void {
        if (
          covered.some(
            (range) => node.start >= range.start && node.end <= range.end,
          )
        ) {
          return
        }

        const built = signatureOf(node)
        if (built.elements < MIN_ELEMENTS) return
        const root =
          node.type === "JSXElement"
            ? jsxName(node.openingElement.name)
            : "#fragment"
        if (IGNORED_ROOTS[root]) return

        const line = node.loc.start.line
        const index = line - 1
        const escaped =
          COMPONENT_DUPLICATION_ESCAPE.test(lines[index] ?? "") ||
          (index > 0 &&
            COMPONENT_DUPLICATION_ESCAPE.test(lines[index - 1] ?? ""))
        if (escaped) return

        const byPath = seen.get(built.signature)
        const previous = byPath?.get(path) ?? byPath?.values().next().value
        if (previous) {
          context.report({
            loc: node.loc,
            messageId: "duplicate",
            data: {
              elements: built.elements,
              path: previous.path,
              line: previous.line,
            },
          })
          covered.push({ start: node.start, end: node.end })
          for (const [signature, occurrences] of seen) {
            const nested = occurrences.get(previous.path)
            if (
              nested &&
              (nested.start !== previous.start ||
                nested.end !== previous.end) &&
              nested.start >= previous.start &&
              nested.end <= previous.end
            ) {
              occurrences.delete(previous.path)
              fileSignatures.get(previous.path)?.delete(signature)
              if (occurrences.size === 0) seen.delete(signature)
            }
          }
          return
        }

        if (byPath) {
          byPath.set(path, {
            path,
            line,
            start: node.start,
            end: node.end,
          })
        } else {
          seen.set(
            built.signature,
            new Map([
              [
                path,
                {
                  path,
                  line,
                  start: node.start,
                  end: node.end,
                },
              ],
            ]),
          )
        }
        let signatures = fileSignatures.get(path)
        if (!signatures) {
          signatures = new Set()
          fileSignatures.set(path, signatures)
        }
        signatures.add(built.signature)
      }

      return {
        Program() {
          // Re-linting a file in a long-lived process replaces its entries.
          const signatures = fileSignatures.get(path)
          if (!signatures) return
          for (const signature of signatures) {
            const occurrences = seen.get(signature)
            occurrences?.delete(path)
            if (occurrences?.size === 0) seen.delete(signature)
          }
          fileSignatures.delete(path)
        },
        JSXElement(node) {
          check(node)
        },
        JSXFragment(node) {
          check(node)
        },
      }
    },
  })
}

export const componentDuplicationRule = createComponentDuplicationRule()

const SERVER_PAGING_ESCAPE = /server-paging:\s*allowed\s*[—–-]\s*\S/
const SERVER_PAGING_PATTERN =
  /\b(?:fetchAllPages|clientPage)\s*(?:<[^>\n]*>)?\s*\(/

/// Reject fetching every page or paginating a collection in the browser.
/// Single-endpoint lists page on the server through `fetchPage`; merged views
/// and non-paged endpoints carry an explicit escape comment with the reason.
export const serverPagingRule = defineRule({
  meta: {
    docs: {
      description:
        "Reject fetchAllPages and clientPage outside the shared query helper unless the line carries a reason.",
    },
    messages: {
      violation:
        "Server paging: client-side pagination or fetch-all is forbidden in screens. Use fetchPage or add `// server-paging: allowed — <reason>`. See docs/agents/interface-design.md.",
    },
  },
  create(context) {
    return {
      Program() {
        const relativePath = relative(SOURCE_ROOT, context.filename)
          .split(sep)
          .join("/")
        if (relativePath === "features/admin/query.ts") return

        const lines = context.sourceCode.text.split("\n")
        if (lines.slice(0, 3).some((line) => SERVER_PAGING_ESCAPE.test(line)))
          return
        lines.forEach((line, index) => {
          if (!SERVER_PAGING_PATTERN.test(line)) return
          if (SERVER_PAGING_ESCAPE.test(line)) return
          const previous = index > 0 ? (lines[index - 1] ?? "") : ""
          if (SERVER_PAGING_ESCAPE.test(previous)) return
          const column = line.search(SERVER_PAGING_PATTERN)
          reportLine(context, index + 1, column, "violation", {})
        })
      },
    }
  },
})

export default definePlugin({
  meta: { name: "leaf" },
  rules: {
    "interface-style": interfaceStyleRule,
    "shared-components": sharedComponentsRule,
    "component-duplication": componentDuplicationRule,
    "server-paging": serverPagingRule,
  },
})
