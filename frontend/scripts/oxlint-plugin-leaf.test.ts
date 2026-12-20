import { join } from "node:path"
import { RuleTester } from "oxlint/plugins-dev"
import { describe, it } from "vitest"
import {
  createComponentDuplicationRule,
  interfaceStyleRule,
  sharedComponentsRule,
} from "./oxlint-plugin-leaf"

RuleTester.describe = describe
RuleTester.it = it

const ROOT = join(import.meta.dirname, "..")

const tester = new RuleTester({
  cwd: ROOT,
  languageOptions: { parserOptions: { lang: "tsx" } },
})

function view(name: string): string {
  return `
export function ${name}View() {
  return (
    <div className="flex items-center gap-2">
      <Icon />
      <div className="min-w-0">
        <p>{${name.toLowerCase()}}</p>
        <p>{${name.toLowerCase()}Id}</p>
      </div>
    </div>
  )
}
`
}

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [{ filename: "src/a.tsx", code: view("User") }],
  invalid: [
    {
      name: "reports the same JSX block in two files even when data expressions differ",
      filename: "src/b.tsx",
      code: view("Node"),
      errors: [{ messageId: "duplicate", line: 4 }],
    },
  ],
})

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [],
  invalid: [
    {
      name: "reports the same JSX block repeated in one file",
      filename: "src/a.tsx",
      code: `${view("User")}\n${view("Node")}`,
      errors: [{ messageId: "duplicate" }],
    },
  ],
})

const small = `
export function View() {
  return (
    <div className="flex items-center">
      <span>{value}</span>
    </div>
  )
}
`

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [
    {
      name: "ignores small JSX blocks (first file)",
      filename: "src/a.tsx",
      code: small,
    },
    {
      name: "ignores small JSX blocks (second file)",
      filename: "src/b.tsx",
      code: small,
    },
  ],
  invalid: [],
})

const nested = `
export function View() {
  return (
    <section className="flex flex-col gap-4">
      <div className="flex items-center gap-2">
        <Icon />
        <div className="min-w-0">
          <p>{title}</p>
          <p>{subtitle}</p>
        </div>
      </div>
      <footer>{caption}</footer>
    </section>
  )
}
`

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [{ filename: "src/a.tsx", code: nested }],
  invalid: [
    {
      name: "reports only the outer block when a nested block repeats too",
      filename: "src/b.tsx",
      code: nested,
      errors: [{ messageId: "duplicate", line: 4 }],
    },
  ],
})

const escaped = view("Node").replace(
  '<div className="flex items-center gap-2">',
  '// component-duplication: allowed — one-off layout\n    <div className="flex items-center gap-2">',
)

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [
    {
      name: "honors the per-line escape comment (first file)",
      filename: "src/a.tsx",
      code: view("User"),
    },
    {
      name: "honors the per-line escape comment (escaped file)",
      filename: "src/b.tsx",
      code: escaped,
    },
  ],
  invalid: [],
})

const form = (id: string) => `
export function View() {
  return (
    <Field id="${id}" label="Name">
      <Select value={value} onValueChange={setValue}>
        <SelectTrigger id="${id}" className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectOption value="a">A</SelectOption>
          <SelectOption value="b">B</SelectOption>
        </SelectContent>
      </Select>
    </Field>
  )
}
`

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [
    {
      name: "ignores repeated composition of a shared form primitive (first file)",
      filename: "src/a.tsx",
      code: form("first"),
    },
    {
      name: "ignores repeated composition of a shared form primitive (second file)",
      filename: "src/b.tsx",
      code: form("second"),
    },
  ],
  invalid: [],
})

const withPlaceholder = (placeholder: string) => `
export function View() {
  return (
    <div className="flex flex-col gap-2">
      <Field placeholder="${placeholder}" />
      <Field />
      <div className="flex items-center">
        <span>{label}</span>
        <span>{hint}</span>
      </div>
    </div>
  )
}
`

tester.run("leaf/component-duplication", createComponentDuplicationRule(), {
  valid: [{ filename: "src/a.tsx", code: withPlaceholder("Search users") }],
  invalid: [
    {
      name: "normalizes non-class string attributes but keeps className",
      filename: "src/b.tsx",
      code: withPlaceholder("Search nodes"),
      errors: [{ messageId: "duplicate", line: 4 }],
    },
  ],
})

tester.run("leaf/interface-style", interfaceStyleRule, {
  valid: [
    {
      name: "allows compliant utilities",
      filename: "src/features/view.tsx",
      code: `
export function View() {
  return <div className="rounded-md shadow-none" />
}
`,
    },
    {
      name: "honors the escape comment",
      filename: "src/features/view.tsx",
      code: `
export function View() {
  return (
    // interface-style: allowed — floating overlay
    <div className="shadow-lg" />
  )
}
`,
    },
  ],
  invalid: [
    {
      name: "rejects banned utilities",
      filename: "src/features/view.tsx",
      code: `export const View = () => <div className="rounded-xl" />\n`,
      errors: [{ messageId: "violation", line: 1 }],
    },
  ],
})

tester.run("leaf/shared-components", sharedComponentsRule, {
  valid: [
    {
      name: "allows the shared confirmation dialog module",
      filename: join(ROOT, "src/components/interface/confirm-dialog.tsx"),
      code: `export const View = () => <AlertDialog />\n`,
    },
    {
      name: "honors the escape comment",
      filename: join(ROOT, "src/features/admin/confirm.tsx"),
      code: `// shared-components: allowed — two-factor dialog with a code field\nexport const View = () => <AlertDialog />\n`,
    },
  ],
  invalid: [
    {
      name: "rejects a raw confirmation dialog outside the shared module",
      filename: join(ROOT, "src/features/admin/confirm.tsx"),
      code: `export const View = () => <AlertDialog />\n`,
      errors: [{ messageId: "violation", line: 1 }],
    },
  ],
})
