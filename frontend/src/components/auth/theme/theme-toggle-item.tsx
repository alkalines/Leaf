import { Monitor, Moon, Palette, Sun } from "lucide-react"
import { useTheme } from "next-themes"
import { useRef } from "react"

import { DropdownMenuItem } from "@/components/ui/dropdown-menu"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"

const THEMES = [
  { value: "system", label: "System", icon: Monitor },
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
] as const

/// Keep arrow keys inside the menu navigating between menu items.
function handleTabsKeyDown(event: React.KeyboardEvent<HTMLDivElement>) {
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return

  const target = event.target
  if (!(target instanceof HTMLElement) || target.getAttribute("role") !== "tab")
    return

  const wrapper = target.closest<HTMLElement>('[role="menuitem"]')
  const content = wrapper?.closest<HTMLElement>(
    '[data-slot="dropdown-menu-content"]',
  )
  if (!wrapper || !content) return

  const items = Array.from(
    content.querySelectorAll<HTMLElement>(
      '[role="menuitem"]:not([aria-disabled="true"])',
    ),
  )
  const currentIndex = items.indexOf(wrapper)
  const nextIndex =
    event.key === "ArrowDown" ? currentIndex + 1 : currentIndex - 1
  const next = items[nextIndex]
  if (!next) return

  event.preventDefault()
  next.focus()
}

/// Theme selector rendered inside the user menu.
export function ThemeToggleItem() {
  const { theme, setTheme, themes = [], forcedTheme } = useTheme()
  const tabsListRef = useRef<HTMLDivElement>(null)
  const available =
    themes.length > 0
      ? THEMES.filter((option) => themes.includes(option.value))
      : [...THEMES]

  const focusActiveTab = () => {
    const activeTab = tabsListRef.current?.querySelector<HTMLElement>(
      '[role="tab"][data-state="active"]',
    )
    activeTab?.focus({ preventScroll: true })
  }

  return (
    <DropdownMenuItem
      onSelect={(event) => event.preventDefault()}
      onFocus={(event) => {
        if (event.target === event.currentTarget) focusActiveTab()
      }}
    >
      <Palette className="text-muted-foreground" />
      <span>Theme</span>

      <Tabs
        className="ml-auto"
        {...(theme !== undefined && { value: theme })}
        onValueChange={(value) => {
          if (!forcedTheme) setTheme(value)
        }}
        onKeyDown={handleTabsKeyDown}
      >
        <TabsList ref={tabsListRef} className="group-data-horizontal/tabs:h-6">
          {available.map((option) => {
            const Icon = option.icon
            return (
              <TabsTrigger
                key={option.value}
                value={option.value}
                className="size-5 p-0"
                aria-label={option.label}
                disabled={Boolean(forcedTheme)}
              >
                <Icon className="size-3" />
              </TabsTrigger>
            )
          })}
        </TabsList>
      </Tabs>
    </DropdownMenuItem>
  )
}
