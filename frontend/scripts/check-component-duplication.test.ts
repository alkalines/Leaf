import { describe, expect, it } from "vitest"
import { findComponentDuplicates } from "./check-component-duplication"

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

describe("findComponentDuplicates", () => {
  it("reports the same JSX block in two files even when data expressions differ", () => {
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: view("User") },
      { path: "src/b.tsx", source: view("Node") },
    ])

    expect(groups).toHaveLength(1)
    expect(groups[0].occurrences.map((item) => item.path)).toEqual([
      "src/a.tsx",
      "src/b.tsx",
    ])
    expect(groups[0].elements).toBeGreaterThanOrEqual(5)
  })

  it("ignores small JSX blocks", () => {
    const small = `
export function View() {
  return (
    <div className="flex items-center">
      <span>{value}</span>
    </div>
  )
}
`
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: small },
      { path: "src/b.tsx", source: small },
    ])

    expect(groups).toHaveLength(0)
  })

  it("reports only the outer block when a nested block repeats too", () => {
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
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: nested },
      { path: "src/b.tsx", source: nested },
    ])

    expect(groups).toHaveLength(1)
    expect(groups[0].occurrences).toHaveLength(2)
    expect(groups[0].signature.startsWith("section")).toBe(true)
  })

  it("honors the per-line escape comment", () => {
    const escaped = view("Node").replace(
      '<div className="flex items-center gap-2">',
      '// component-duplication: allowed — one-off layout\n    <div className="flex items-center gap-2">',
    )
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: view("User") },
      { path: "src/b.tsx", source: escaped },
    ])

    expect(groups).toHaveLength(0)
  })

  it("ignores repeated composition of a shared form primitive", () => {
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
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: form("first") },
      { path: "src/b.tsx", source: form("second") },
    ])

    expect(groups).toHaveLength(0)
  })

  it("normalizes non-class string attributes but keeps className", () => {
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
    const groups = findComponentDuplicates([
      { path: "src/a.tsx", source: withPlaceholder("Search users") },
      { path: "src/b.tsx", source: withPlaceholder("Search nodes") },
    ])

    expect(groups).toHaveLength(1)
  })
})
