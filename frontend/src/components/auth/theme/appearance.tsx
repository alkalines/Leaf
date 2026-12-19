import { cn } from "cn"
import { Monitor, Moon, Sun } from "lucide-react"
import { useTheme } from "next-themes"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import {
  Field,
  FieldContent,
  FieldLabel,
  FieldTitle,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import {
  consolePreferences,
  parsePositiveInteger,
  parsePositiveNumber,
} from "@/features/servers/console-preferences"
import {
  errorMessage,
  useSession,
  useUpdateMe,
} from "@/features/sessions/hooks"

export type AppearanceProps = {
  className?: string
}

const OPTIONS = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
] as const

function customizationObject(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return {}
  }

  return { ...(value as Record<string, unknown>) }
}

/// Appearance selector backed by `next-themes` and the account preference,
/// plus the console row and font-size preferences.
export function Appearance({ className }: AppearanceProps) {
  const { theme, setTheme, themes = [], forcedTheme } = useTheme()
  const session = useSession()
  const update = useUpdateMe()
  const account = session.data
  const [rows, setRows] = useState("")
  const [fontSize, setFontSize] = useState("")
  const [mounted, setMounted] = useState(false)

  useEffect(() => setMounted(true), [])
  useEffect(() => {
    if (!account) return
    const preferences = consolePreferences(account.customization)
    setRows(preferences.rows ? String(preferences.rows) : "")
    setFontSize(String(preferences.fontSize))
  }, [account])

  const available =
    themes.length > 0
      ? OPTIONS.filter((option) => themes.includes(option.value))
      : [...OPTIONS]
  const current = forcedTheme ?? (mounted ? (theme ?? "system") : "")

  function choose(value: string) {
    if (forcedTheme) return
    setTheme(value)
  }

  async function saveConsole(event: { preventDefault: () => void }) {
    event.preventDefault()
    if (!account) return

    const customization = customizationObject(account.customization)
    const parsedRows = parsePositiveInteger(rows)
    if (parsedRows === undefined) {
      delete customization.console_rows
    } else {
      customization.console_rows = parsedRows
    }
    const parsedFontSize = parsePositiveNumber(fontSize)
    if (parsedFontSize === undefined) {
      delete customization.console_font_size
    } else {
      customization.console_font_size = parsedFontSize
    }

    try {
      await update.mutateAsync({ customization })
      toast.success("Console preferences saved.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">Appearance</h2>
      <Card className={cn(className)}>
        <CardContent>
          <Field>
            <FieldLabel>Theme</FieldLabel>
            <RadioGroup
              value={current}
              onValueChange={choose}
              className="grid grid-cols-2 gap-3 sm:grid-cols-3"
              disabled={!mounted || Boolean(forcedTheme)}
            >
              {available.map((option) => {
                const Icon = option.icon
                return (
                  <FieldLabel
                    key={option.value}
                    htmlFor={`theme-${option.value}`}
                  >
                    <Field orientation="horizontal">
                      <FieldContent>
                        <div className="flex items-center justify-between gap-2">
                          <FieldTitle>
                            <Icon className="size-4 text-muted-foreground" />
                            {option.label}
                          </FieldTitle>
                          <RadioGroupItem
                            value={option.value}
                            id={`theme-${option.value}`}
                          />
                        </div>
                      </FieldContent>
                    </Field>
                  </FieldLabel>
                )
              })}
            </RadioGroup>
          </Field>
        </CardContent>
      </Card>

      <div className="mt-6">
        <h2 className="mb-3 text-sm font-semibold">Console</h2>
        <Card className={cn(className)}>
          <form onSubmit={saveConsole}>
            <CardContent className="flex flex-col gap-4 sm:flex-row sm:items-end">
              <Field>
                <FieldLabel htmlFor="console-rows">Console rows</FieldLabel>
                <Input
                  id="console-rows"
                  type="number"
                  min={1}
                  value={rows}
                  disabled={!account || update.isPending}
                  onChange={(event) => setRows(event.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="console-font-size">
                  Console font size
                </FieldLabel>
                <Input
                  id="console-font-size"
                  type="number"
                  min={1}
                  step={1}
                  value={fontSize}
                  disabled={!account || update.isPending}
                  onChange={(event) => setFontSize(event.target.value)}
                />
              </Field>
            </CardContent>
            <CardFooter>
              <Button
                type="submit"
                size="sm"
                disabled={!account || update.isPending}
              >
                Save console preferences
              </Button>
            </CardFooter>
          </form>
        </Card>
      </div>
    </div>
  )
}
