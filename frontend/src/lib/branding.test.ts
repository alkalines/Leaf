import { describe, expect, it } from "vitest"
import { contrastRatio, readableBrandColor } from "./branding"

const LIGHT = "#ffffff"
const DARK = "#0a0a0a"

describe("readableBrandColor", () => {
  it("lightens a dark brand color on the dark theme and keeps its hue", () => {
    const shade = readableBrandColor("#0f172a", "dark")

    expect(contrastRatio("#0f172a", DARK)).toBeLessThan(3)
    expect(contrastRatio(shade, DARK)).toBeGreaterThanOrEqual(3)
    const [red, green, blue] = [1, 3, 5].map((start) =>
      Number.parseInt(shade.slice(start, start + 2), 16),
    )
    expect(blue).toBeGreaterThan(green)
    expect(green).toBeGreaterThan(red)
  })

  it("darkens a pale brand color on the light theme", () => {
    const shade = readableBrandColor("#fde68a", "light")

    expect(contrastRatio("#fde68a", LIGHT)).toBeLessThan(3)
    expect(contrastRatio(shade, LIGHT)).toBeGreaterThanOrEqual(3)
  })

  it("keeps a color that is already readable", () => {
    expect(readableBrandColor("#0f172a", "light")).toBe("#0f172a")
    expect(readableBrandColor("#2563eb", "dark")).toBe("#2563eb")
  })

  it("reaches the contrast for black and white", () => {
    expect(
      contrastRatio(readableBrandColor("#000000", "dark"), DARK),
    ).toBeGreaterThanOrEqual(3)
    expect(
      contrastRatio(readableBrandColor("#ffffff", "light"), LIGHT),
    ).toBeGreaterThanOrEqual(3)
  })

  it("returns an invalid color unchanged", () => {
    expect(readableBrandColor("tomato", "dark")).toBe("tomato")
  })
})
