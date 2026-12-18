/// The xterm font size when the account has no preference.
export const DEFAULT_CONSOLE_FONT_SIZE = 13

/// The terminal sizing values the account configured in its profile.
export type ConsolePreferences = {
  rows?: number
  fontSize: number
}

/// Read the console row count and font size from the account's display
/// customization values, ignoring absent or malformed entries.
export function consolePreferences(customization: unknown): ConsolePreferences {
  if (typeof customization !== "object" || customization === null) {
    return { fontSize: DEFAULT_CONSOLE_FONT_SIZE }
  }

  const values = customization as Record<string, unknown>

  return {
    rows: positiveInteger(values.console_rows),
    fontSize:
      positiveNumber(values.console_font_size) ?? DEFAULT_CONSOLE_FONT_SIZE,
  }
}

/// Parse a typed positive integer, or `undefined` when blank or malformed.
export function parsePositiveInteger(value: string): number | undefined {
  const trimmed = value.trim()
  if (!/^\d+$/u.test(trimmed)) return undefined

  return positiveInteger(Number(trimmed))
}

/// Parse a typed positive number, or `undefined` when blank or malformed.
export function parsePositiveNumber(value: string): number | undefined {
  const trimmed = value.trim()
  if (trimmed === "") return undefined

  return positiveNumber(Number(trimmed))
}

function positiveInteger(value: unknown): number | undefined {
  return typeof value === "number" && Number.isInteger(value) && value > 0
    ? value
    : undefined
}

function positiveNumber(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? value
    : undefined
}
