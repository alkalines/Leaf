/// Interface style guard: rejects the decorative utilities banned by
/// `docs/agents/interface-design.md` across application source.
///
/// A legitimate exception is marked on the line, or directly above it, with
/// `// interface-style: allowed — <reason>` (or the CSS comment equivalent).

import { readdirSync, readFileSync } from "node:fs"
import { join, relative, sep } from "node:path"

type Rule = {
  name: string
  pattern: RegExp
}

const RULES: readonly Rule[] = [
  { name: "backdrop blur", pattern: /backdrop-blur/ },
  { name: "gradient background", pattern: /\bbg-gradient-/ },
  { name: "gradient text clip", pattern: /\bbg-clip-text\b/ },
  { name: "transparent text", pattern: /\btext-transparent\b/ },
  {
    name: "oversized radius",
    pattern: /\brounded-(?:[a-z]+-)?(?:xl|2xl|3xl|4xl)\b/,
  },
  {
    name: "shadow outside floating overlays",
    pattern: /\bshadow-(?!none\b)[a-z0-9][\w-]*/,
  },
  {
    name: "tinted semantic background",
    pattern: /\bbg-(?:success|warning|info|destructive)(?:\/|\b)/,
  },
]

const ESCAPE = /interface-style:\s*allowed\s*[—–-]\s*\S/

const SOURCE_ROOT = join(import.meta.dirname, "..", "src")
// Vendored ReUI data-grid internals carry their own generated utilities; their
// surface variables are mapped to the neutral tokens in index.css.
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
    if (!/\.(?:ts|tsx|css)$/u.test(entry.name)) continue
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
  const violations: Violation[] = []
  const lines = readFileSync(file, "utf8").split("\n")

  lines.forEach((line, index) => {
    if (ESCAPE.test(line)) return
    const previous = index > 0 ? lines[index - 1] : ""
    if (ESCAPE.test(previous)) return

    for (const rule of RULES) {
      if (!rule.pattern.test(line)) continue
      violations.push({
        file: relative(process.cwd(), file).split(sep).join("/"),
        line: index + 1,
        rule: rule.name,
        text: line.trim(),
      })
    }
  })

  return violations
}

const violations = sourceFiles(SOURCE_ROOT).flatMap(scanFile)

if (violations.length > 0) {
  for (const violation of violations) {
    console.error(
      `${violation.file}:${violation.line} [interface-style] ${violation.rule}: ${violation.text}`,
    )
  }
  console.error(
    `\n${violations.length} interface style violation(s). See docs/agents/interface-design.md.`,
  )
  process.exit(1)
}

console.log("Interface style check passed.")
