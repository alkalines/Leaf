import { describe, expect, it } from "vitest"
import { formatAge, formatAgeSeconds } from "./time"

describe("formatAge", () => {
  const now = new Date("2026-12-15T12:00:00Z")

  it("reads a fresh timestamp as just now", () => {
    expect(formatAge("2026-12-15T11:59:58Z", now)).toBe("just now")
  })

  it("counts seconds, minutes and hours", () => {
    expect(formatAge("2026-12-15T11:59:30Z", now)).toBe("30 seconds ago")
    expect(formatAge("2026-12-15T11:50:00Z", now)).toBe("10 minutes ago")
    expect(formatAge("2026-12-15T09:00:00Z", now)).toBe("3 hours ago")
  })

  it("uses one unit, never two", () => {
    expect(formatAge("2026-12-15T11:58:30Z", now)).toBe("1 minute ago")
    expect(formatAge("2026-12-15T10:59:00Z", now)).toBe("1 hour ago")
  })

  it("reads a day or more as days", () => {
    expect(formatAge("2026-12-14T11:00:00Z", now)).toBe("1 day ago")
    expect(formatAge("2026-12-10T12:00:00Z", now)).toBe("5 days ago")
  })

  it("keeps a timestamp in the future from reading as negative", () => {
    expect(formatAge("2026-12-15T12:00:30Z", now)).toBe("just now")
  })

  it("says never for a missing timestamp", () => {
    expect(formatAge(null, now)).toBe("never")
  })
})

describe("formatAgeSeconds", () => {
  it("formats a server-provided age in one unit", () => {
    expect(formatAgeSeconds(3)).toBe("just now")
    expect(formatAgeSeconds(45)).toBe("45 seconds ago")
    expect(formatAgeSeconds(600)).toBe("10 minutes ago")
    expect(formatAgeSeconds(86_400)).toBe("1 day ago")
  })
})
