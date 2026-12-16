import { Monitor, Moon, Sun } from "lucide-react"
import { useTheme } from "next-themes"

import {
  DropdownMenuGroup,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
} from "@/components/ui/dropdown-menu"

const THEMES = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
] as const

/// Theme selector rendered inside the user menu.
export function ThemeToggleItem() {
  const { theme, setTheme, themes = [], forcedTheme } = useTheme()
  const available =
    themes.length > 0
      ? THEMES.filter((option) => themes.includes(option.value))
      : [...THEMES]

  return (
    <DropdownMenuGroup>
      <DropdownMenuLabel>Theme</DropdownMenuLabel>
      <DropdownMenuRadioGroup
        value={forcedTheme ?? theme ?? "system"}
        onValueChange={(value) => {
          if (!forcedTheme) setTheme(value)
        }}
      >
        {available.map((option) => {
          const Icon = option.icon
          return (
            <DropdownMenuRadioItem
              key={option.value}
              value={option.value}
              disabled={Boolean(forcedTheme)}
            >
              <Icon className="text-muted-foreground" />
              {option.label}
            </DropdownMenuRadioItem>
          )
        })}
      </DropdownMenuRadioGroup>
    </DropdownMenuGroup>
  )
}
