import { describe, expect, it } from "vitest"
import { findInterfaceStyleViolations } from "./check-interface-style-css"

describe("CSS interface style guard", () => {
  it("accepts compliant @apply and selectors", () => {
    const css = `
@layer base {
  body {
    @apply border-border outline-ring/50 bg-background;
  }
  .rounded-md {
    box-shadow: none;
  }
}
`
    expect(findInterfaceStyleViolations(css, "src/index.css")).toEqual([])
  })

  it("reports banned utilities in @apply with line and column", () => {
    const css = `body {\n  @apply rounded-xl shadow-lg;\n}\n`
    expect(findInterfaceStyleViolations(css, "src/index.css")).toEqual([
      {
        file: "src/index.css",
        line: 2,
        column: 10,
        rule: "oversized radius",
      },
      {
        file: "src/index.css",
        line: 2,
        column: 21,
        rule: "shadow outside floating overlays",
      },
    ])
  })

  it("reports banned utilities in selectors and @source inline", () => {
    const css = `.bg-gradient-to-r {\n  color: red;\n}\n@source inline("text-transparent");\n`
    expect(
      findInterfaceStyleViolations(css, "src/index.css").map((violation) => [
        violation.line,
        violation.rule,
      ]),
    ).toEqual([
      [1, "gradient background"],
      [4, "transparent text"],
    ])
  })

  it("honors the escape comment on the same or previous line", () => {
    const css = `
body {
  /* interface-style: allowed — floating overlay */
  @apply shadow-lg;
  @apply rounded-xl; /* interface-style: allowed — demo card */
}
`
    expect(findInterfaceStyleViolations(css, "src/index.css")).toEqual([])
  })

  it("reports the actual line in a multi-line @apply", () => {
    const css = `body {\n  @apply\n    bg-background\n    rounded-2xl;\n}\n`
    const violations = findInterfaceStyleViolations(css, "src/index.css")
    expect(violations).toHaveLength(1)
    expect(violations[0]).toMatchObject({
      line: 4,
      rule: "oversized radius",
    })
  })

  it("ignores banned names inside comments", () => {
    const css = `/* never use rounded-xl or shadow-lg */\nbody {\n  @apply bg-background;\n}\n`
    expect(findInterfaceStyleViolations(css, "src/index.css")).toEqual([])
  })
})
