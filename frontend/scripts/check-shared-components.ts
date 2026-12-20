/// Shared component guard: rejects hand-rolled copies of the shared building
/// blocks (confirmation dialog, data-grid columns, client paging, password
/// input, field wrapper, error text, settings card, status badge, and the
/// query error wrapper) across application source.
///
/// A legitimate exception is marked on the line, or directly above it, with
/// `// shared-components: allowed — <reason>`.

import { readdirSync, readFileSync } from "node:fs"
import { join, relative, sep } from "node:path"

type Rule = {
  name: string
  pattern: RegExp
  allowed: Record<string, true>
}

const RULES: readonly Rule[] = [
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

const ESCAPE = /shared-components:\s*allowed\s*[—–-]\s*\S/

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
    if (!/\.(?:ts|tsx)$/u.test(entry.name)) continue
    if (entry.name.includes(".test.")) continue
    if (SKIPPED_FILES[entry.name]) continue
    files.push(join(directory, entry.name))
  }

  return files
}

type Violation = {
  file: string
  line: number
  rule: string
  text: string
}

function scanFile(file: string): Violation[] {
  const relativePath = relative(SOURCE_ROOT, file).split(sep).join("/")
  const lines = readFileSync(file, "utf8").split("\n")
  const violations: Violation[] = []

  function escaped(index: number): boolean {
    if (ESCAPE.test(lines[index])) return true
    return index > 0 && ESCAPE.test(lines[index - 1])
  }

  function report(index: number, rule: string) {
    violations.push({
      file: relative(process.cwd(), file).split(sep).join("/"),
      line: index + 1,
      rule,
      text: lines[index].trim(),
    })
  }

  lines.forEach((line, index) => {
    if (escaped(index)) return

    for (const rule of RULES) {
      if (rule.allowed[relativePath]) continue
      if (rule.pattern.test(line)) report(index, rule.name)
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
      report(index, "raw field wrapper")
    }

    if (
      relativePath !== "features/admin/kit.tsx" &&
      QUERY_WRAPPER.test(line) &&
      lines
        .slice(index + 1, index + 13)
        .some((next) => RAW_QUERY_ERROR.test(next))
    ) {
      report(index, "raw query error wrapper")
    }
  })

  return violations
}

const violations = sourceFiles(SOURCE_ROOT).flatMap(scanFile)

if (violations.length > 0) {
  for (const violation of violations) {
    console.error(
      `${violation.file}:${violation.line} [shared-components] ${violation.rule}: ${violation.text}`,
    )
  }
  console.error(
    `\n${violations.length} shared component violation(s). See docs/agents/interface-design.md.`,
  )
  process.exit(1)
}

console.log("Shared component check passed.")
