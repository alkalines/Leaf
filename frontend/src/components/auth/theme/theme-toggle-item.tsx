import { cn } from "cn"
import { Monitor, Moon, Palette, Sun } from "lucide-react"
import { useTheme } from "next-themes"
import { DropdownMenuItem } from "@/components/ui/dropdown-menu"
import { useTranslation } from "@/lib/i18n"

const THEMES = [
  { value: "system", label: "account.menu.theme.system", icon: Monitor },
  { value: "light", label: "account.menu.theme.light", icon: Sun },
  { value: "dark", label: "account.menu.theme.dark", icon: Moon },
] as const

/// Theme selector rendered inside the account menu. It uses plain icon
/// buttons instead of a tab strip so the menu stays a single listbox-like
/// surface.
export function ThemeToggleItem() {
  const { t } = useTranslation()
  const { theme, setTheme, themes = [], forcedTheme } = useTheme()
  const available =
    themes.length > 0
      ? THEMES.filter((option) => themes.includes(option.value))
      : [...THEMES]

  return (
    <DropdownMenuItem
      onSelect={(event) => event.preventDefault()}
      className="flex items-center gap-2"
    >
      <Palette className="text-muted-foreground" />
      <span>{t("account.menu.theme")}</span>
      <fieldset className="m-0 ml-auto flex min-w-0 items-center gap-0.5 rounded-md border p-0.5">
        <legend className="sr-only">{t("account.menu.theme")}</legend>
        {available.map((option) => {
          const Icon = option.icon
          const active = theme === option.value
          return (
            <button
              type="button"
              key={option.value}
              aria-label={t(option.label)}
              aria-pressed={active}
              disabled={Boolean(forcedTheme)}
              onClick={(event) => {
                event.preventDefault()
                event.stopPropagation()
                if (!forcedTheme) setTheme(option.value)
              }}
              className={cn(
                "flex size-5 items-center justify-center rounded-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:opacity-50",
                active && "bg-muted text-foreground",
              )}
            >
              <Icon className="size-3" />
            </button>
          )
        })}
      </fieldset>
    </DropdownMenuItem>
  )
}
