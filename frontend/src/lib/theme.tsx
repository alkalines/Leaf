//! Theme provider driven by installation branding, with signed-in appearance
//! persistence through the panel profile endpoint.

import { ThemeProvider as NextThemesProvider, useTheme } from "next-themes"
import { type ReactNode, useEffect, useMemo, useRef } from "react"
import { type PublicBrandingView, updateMe } from "@/client"
import { useSession } from "@/features/sessions/hooks"

/// Resolved theme constraints the `next-themes` provider accepts.
export type ThemeSettings = {
  themes: string[]
  defaultTheme: string
  forcedTheme?: string
  enableSystem: boolean
}

/// Resolve enabled modes, default, and forced theme from branding.
///
/// A disabled mode is excluded from the picker and falls back to an enabled
/// mode, matching the panel's own resolution rules.
export function resolveThemeSettings(
  branding: PublicBrandingView,
): ThemeSettings {
  const light = branding.light_enabled
  const dark = branding.dark_enabled
  const themes = [...(light ? ["light"] : []), ...(dark ? ["dark"] : [])]
  const enableSystem = light && dark
  const isAllowed = (mode: string | undefined): boolean => {
    if (mode === "light") return light
    if (mode === "dark") return dark
    if (mode === "system") return enableSystem

    return false
  }
  const fallback = light ? "light" : dark ? "dark" : "light"

  let forcedTheme = branding.forced_theme ?? undefined
  if (forcedTheme !== undefined && !isAllowed(forcedTheme)) {
    forcedTheme = undefined
  }

  let defaultTheme = branding.default_theme
  if (!isAllowed(defaultTheme)) {
    defaultTheme = fallback
  }

  return {
    themes: themes.length > 0 ? themes : ["light"],
    defaultTheme,
    forcedTheme,
    enableSystem,
  }
}

/// Coerce a server-resolved theme into a mode the provider currently allows.
function allowedTheme(value: string, settings: ThemeSettings): string {
  if (value === "system") {
    if (settings.enableSystem) return "system"

    return settings.defaultTheme === "system"
      ? (settings.themes[0] ?? "light")
      : settings.defaultTheme
  }

  return settings.themes.includes(value) ? value : settings.defaultTheme
}

type ThemePersistenceProps = {
  branding: PublicBrandingView
  settings: ThemeSettings
}

/// Apply the signed-in user's saved appearance and persist later changes.
///
/// Anonymous visitors keep their preference in `localStorage` only, which
/// `next-themes` already handles.
function ThemePersistence({ branding, settings }: ThemePersistenceProps) {
  const { theme, setTheme } = useTheme()
  const session = useSession()
  const signedIn = Boolean(session.data)
  const appearance = session.data?.appearance ?? undefined
  const lastTheme = useRef<string | undefined>(undefined)
  const appliedAppearance = useRef<string | undefined>(undefined)

  // Apply the saved profile appearance once per distinct server value.
  useEffect(() => {
    if (!signedIn) {
      appliedAppearance.current = undefined
      return
    }

    if (branding.forced_theme || !appearance) return
    if (appliedAppearance.current === appearance) return

    appliedAppearance.current = appearance
    const next = allowedTheme(appearance, settings)
    lastTheme.current = next
    setTheme(next)
  }, [signedIn, branding.forced_theme, appearance, settings, setTheme])

  // Persist user-initiated changes while signed in.
  useEffect(() => {
    if (theme === undefined) return

    if (lastTheme.current === undefined) {
      lastTheme.current = theme

      return
    }

    if (lastTheme.current === theme) return

    lastTheme.current = theme

    if (!signedIn) return

    void (async () => {
      try {
        await updateMe({ body: { appearance: theme } })
      } catch {
        // The local preference still applies; the next save can retry.
      }
    })()
  }, [theme, signedIn])

  return null
}

export type PanelThemeProviderProps = {
  branding: PublicBrandingView
  children: ReactNode
}

/// Wrap the application in `next-themes` configured from public branding.
export function PanelThemeProvider({
  branding,
  children,
}: PanelThemeProviderProps) {
  const settings = useMemo(() => resolveThemeSettings(branding), [branding])

  return (
    <NextThemesProvider
      attribute="class"
      defaultTheme={settings.defaultTheme}
      disableTransitionOnChange
      enableSystem={settings.enableSystem}
      forcedTheme={settings.forcedTheme}
      storageKey="theme"
      themes={settings.themes}
    >
      {children}
      <ThemePersistence branding={branding} settings={settings} />
    </NextThemesProvider>
  )
}
