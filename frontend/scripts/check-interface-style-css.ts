import { readFileSync, readdirSync, statSync } from "node:fs"
import { join, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import postcss from "postcss"
import type { AtRule } from "postcss"
import {
  INTERFACE_STYLE_ESCAPE,
  INTERFACE_STYLE_RULES,
} from "./interface-style-rules.ts"

export type CssViolation = {
  file: string
  line: number
  column: number
  rule: string
}

type Position = {
  line: number
  column: number
}

function scanText(
  text: string,
  start: Position,
  file: string,
  lines: readonly string[],
  violations: CssViolation[],
): void {
  for (const rule of INTERFACE_STYLE_RULES) {
    const flags = rule.pattern.flags.includes("g")
      ? rule.pattern.flags
      : `${rule.pattern.flags}g`
    const pattern = new RegExp(rule.pattern.source, flags)
    let match = pattern.exec(text)
    while (match !== null) {
      const before = text.slice(0, match.index)
      const lineBreaks = before.split("\n").length - 1
      const line = start.line + lineBreaks
      const lastBreak = before.lastIndexOf("\n")
      const column =
        lastBreak === -1 ? start.column + match.index : match.index - lastBreak
      const current = lines[line - 1] ?? ""
      const previous = line > 1 ? (lines[line - 2] ?? "") : ""
      if (
        !INTERFACE_STYLE_ESCAPE.test(current) &&
        !INTERFACE_STYLE_ESCAPE.test(previous)
      ) {
        violations.push({ file, line, column, rule: rule.name })
      }
      match = pattern.exec(text)
    }
  }
}

function atRuleParamsStart(atRule: AtRule): Position {
  const start = atRule.source?.start ?? { line: 1, column: 1 }
  const afterName = atRule.raws.afterName ?? " "
  const breaks = afterName.split("\n")
  if (breaks.length === 1) {
    return {
      line: start.line,
      column: start.column + 1 + atRule.name.length + afterName.length,
    }
  }
  return {
    line: start.line + breaks.length - 1,
    column: (breaks.at(-1)?.length ?? 0) + 1,
  }
}

export function findInterfaceStyleViolations(
  css: string,
  file = "style.css",
): CssViolation[] {
  const root = postcss.parse(css, { from: file })
  const lines = css.split("\n")
  const violations: CssViolation[] = []

  root.walk((node) => {
    if (node.type === "atrule") {
      if (node.params.trim() !== "") {
        scanText(node.params, atRuleParamsStart(node), file, lines, violations)
      }
      return
    }
    if (node.type === "rule") {
      scanText(
        node.selector,
        node.source?.start ?? { line: 1, column: 1 },
        file,
        lines,
        violations,
      )
    }
  })

  return violations
}

function collectCssFiles(target: string, files: string[]): void {
  if (statSync(target).isFile()) {
    if (target.endsWith(".css")) files.push(target)
    return
  }
  for (const entry of readdirSync(target)) {
    collectCssFiles(join(target, entry), files)
  }
}

function run(): number {
  const targets = process.argv.slice(2)
  const files: string[] = []
  for (const target of targets.length > 0 ? targets : ["src"]) {
    collectCssFiles(target, files)
  }

  let violations = 0
  for (const file of files.sort()) {
    const displayFile = file.replaceAll("\\", "/")
    const css = readFileSync(file, "utf8")
    try {
      for (const violation of findInterfaceStyleViolations(css, displayFile)) {
        console.error(
          `${violation.file}:${violation.line}:${violation.column}: error leaf(interface-style): Interface style: ${violation.rule}. See docs/agents/interface-design.md.`,
        )
        violations += 1
      }
    } catch (error) {
      if (error instanceof postcss.CssSyntaxError) {
        console.error(
          `${displayFile}:${error.line}:${error.column}: CSS parse error: ${error.reason}`,
        )
        violations += 1
      } else {
        throw error
      }
    }
  }
  return violations === 0 ? 0 : 1
}

const entry = process.argv[1]
if (entry && resolve(entry) === fileURLToPath(import.meta.url)) {
  process.exitCode = run()
}
