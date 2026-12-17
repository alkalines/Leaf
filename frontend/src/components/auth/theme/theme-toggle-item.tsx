import { cn } from "cn"
import { Monitor, Moon, Palette, Sun } from "lucide-react"
import { useTheme } from "next-themes"

import { DropdownMenuItem } from "@/components/ui/dropdown-menu"

const THEMES = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
] as const

/// Theme selector rendered inside the account menu. It uses plain icon
/// buttons instead of a tab strip so the menu stays a single listbox-like
/// surface.
export function ThemeToggleItem() {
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
      <span>Theme</span>
      <fieldset className="m-0 ml-auto flex min-w-0 items-center gap-0.5 rounded-md border p-0.5">
        <legend className="sr-only">Theme</legend>
        {available.map((option) => {
          const Icon = option.icon
          const active = theme === option.value
          return (
            <button
              key={option.value}
              type="button"
              aria-label={option.label}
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
