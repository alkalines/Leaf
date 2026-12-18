import { cn } from "cn"
import { Monitor, Moon, Sun } from "lucide-react"
import { useTheme } from "next-themes"
import { useEffect, useState } from "react"
import { Card, CardContent } from "@/components/ui/card"
import {
  Field,
  FieldContent,
  FieldLabel,
  FieldTitle,
} from "@/components/ui/field"
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group"
import { useTranslation } from "@/lib/i18n"

export type AppearanceProps = {
  className?: string
}

const OPTIONS = [
  {
    value: "system",
    labelKey: "settings.appearance.system",
    icon: Monitor,
  },
  { value: "light", labelKey: "settings.appearance.light", icon: Sun },
  { value: "dark", labelKey: "settings.appearance.dark", icon: Moon },
] as const

/// Appearance selector backed by `next-themes` and the account preference.
export function Appearance({ className }: AppearanceProps) {
  const { t } = useTranslation()
  const { theme, setTheme, themes = [], forcedTheme } = useTheme()
  const [mounted, setMounted] = useState(false)

  useEffect(() => setMounted(true), [])

  const available =
    themes.length > 0
      ? OPTIONS.filter((option) => themes.includes(option.value))
      : [...OPTIONS]
  const current = forcedTheme ?? (mounted ? (theme ?? "system") : "")

  function choose(value: string) {
    if (forcedTheme) return
    setTheme(value)
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("settings.appearance.title")}
      </h2>
      <Card className={cn(className)}>
        <CardContent>
          <Field>
            <FieldLabel>{t("settings.appearance.theme")}</FieldLabel>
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
                            {t(option.labelKey)}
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
    </div>
  )
}
