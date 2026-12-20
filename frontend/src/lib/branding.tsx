//! Public installation branding: fetched before authentication and applied to
//! the document, theme defaults, and shared brand components.

import { useQuery, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { cn } from "cn"
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
} from "react"
import { getPublicBranding, type PublicBrandingView } from "@/client"

/// The attribution metadata the panel reports when branding is unavailable.
export const DEFAULT_ATTRIBUTION = {
  text: "Powered by Alkalines Leaf",
  url: "https://github.com/alkalines/Leaf",
  visible: true,
} as const

/// Branding used before the public endpoint answers or when it fails.
export const DEFAULT_BRANDING: PublicBrandingView = {
  site_name: "Alkalines Leaf",
  logo: null,
  favicon: null,
  primary_color: "#0f172a",
  accent_color: "#2563eb",
  default_theme: "system",
  light_enabled: true,
  dark_enabled: true,
  forced_theme: null,
  attribution: { ...DEFAULT_ATTRIBUTION },
  default_language: "en-US",
  display_width: "normal",
  navigation_layout: "side",
}

/// Shared query key so the root loader and the provider read one cache entry.
export const brandingQueryKey = ["branding"] as const

/// Fetch public branding, falling back to defaults on any failure.
///
/// Branding is optional chrome: a missing or broken endpoint must never block
/// the sign-in screen or surface a toast.
export async function fetchBranding(): Promise<PublicBrandingView> {
  try {
    const { data } = await getPublicBranding({ throwOnError: true })

    return data
  } catch {
    return DEFAULT_BRANDING
  }
}

type BrandingContextValue = {
  branding: PublicBrandingView
  refresh: () => Promise<void>
}

const BrandingContext = createContext<BrandingContextValue | undefined>(
  undefined,
)

/// Parse `#rrggbb` into channel values, or `null` for an invalid color.
function parseHexColor(color: string): [number, number, number] | null {
  const match = /^#?([0-9a-f]{6})$/iu.exec(color.trim())

  if (!match?.[1]) return null

  const value = Number.parseInt(match[1], 16)

  return [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff]
}

/// Relative luminance of an sRGB color, used to pick readable foreground text.
function relativeLuminance([red, green, blue]: [number, number, number]) {
  const linear = (channel: number) => {
    const normalized = channel / 255

    return normalized <= 0.03928
      ? normalized / 12.92
      : ((normalized + 0.055) / 1.055) ** 2.4
  }

  return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

/// Choose black or white text for the given background color.
export function foregroundForColor(color: string): string {
  const parsed = parseHexColor(color)

  if (!parsed) return "#ffffff"

  return relativeLuminance(parsed) > 0.45 ? "#000000" : "#ffffff"
}

/// Apply site name, favicon, and palette variables to the live document.
function applyBranding(branding: PublicBrandingView) {
  document.title = branding.site_name

  const root = document.documentElement
  root.style.setProperty("--primary", branding.primary_color)
  root.style.setProperty(
    "--primary-foreground",
    foregroundForColor(branding.primary_color),
  )
  root.style.setProperty("--accent", branding.accent_color)
  root.style.setProperty(
    "--accent-foreground",
    foregroundForColor(branding.accent_color),
  )

  let icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
  if (branding.favicon) {
    if (!icon) {
      icon = document.createElement("link")
      icon.rel = "icon"
      document.head.appendChild(icon)
    }
    icon.href = branding.favicon
  } else if (icon) {
    icon.remove()
  }
}

export type BrandingProviderProps = {
  children: ReactNode
  initialBranding?: PublicBrandingView
}

/// Provide public branding to the tree and keep the document in sync.
export function BrandingProvider({
  children,
  initialBranding,
}: BrandingProviderProps) {
  const queryClient = useQueryClient()
  const query = useQuery({
    queryKey: brandingQueryKey,
    queryFn: fetchBranding,
    initialData: initialBranding,
    staleTime: 60_000,
  })
  const branding = query.data ?? DEFAULT_BRANDING

  useEffect(() => {
    applyBranding(branding)
  }, [branding])

  const refresh = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: brandingQueryKey })
  }, [queryClient])

  const value = useMemo(() => ({ branding, refresh }), [branding, refresh])

  return (
    <BrandingContext.Provider value={value}>
      {children}
    </BrandingContext.Provider>
  )
}

/// Read the active installation branding.
export function useBranding(): BrandingContextValue {
  const value = useContext(BrandingContext)

  if (!value) {
    throw new Error("useBranding must be used within BrandingProvider")
  }

  return value
}

/// Read the active branding when a provider is present, otherwise `undefined`.
export function useOptionalBranding(): BrandingContextValue | undefined {
  return useContext(BrandingContext)
}

export type BrandmarkProps = {
  className?: string
}

/// The configured logo, or the site name when no logo is set.
export function Brandmark({ className }: BrandmarkProps) {
  const { branding } = useBranding()

  if (branding.logo) {
    return (
      <img
        alt={branding.site_name}
        className={cn("h-8 w-auto", className)}
        src={branding.logo}
      />
    )
  }

  return (
    <span className={cn("text-lg font-semibold tracking-tight", className)}>
      {branding.site_name}
    </span>
  )
}

export type BrandLinkProps = {
  to: "/" | "/admin"
  className?: string
  children?: ReactNode
}

/// The brand home link: the configured logo or site name opening the given
/// home route, with optional trailing content such as the Admin label.
export function BrandLink({ to, className, children }: BrandLinkProps) {
  return (
    <Link
      to={to}
      className={cn("flex items-center gap-2 text-sm font-semibold", className)}
    >
      <Brandmark className="truncate" />
      {children}
    </Link>
  )
}

export type BrandingFooterProps = {
  className?: string
}

/// The attribution footer, omitted when an administrator hides it.
export function BrandingFooter({ className }: BrandingFooterProps) {
  const { branding } = useBranding()

  if (!branding.attribution.visible) return null

  return (
    <footer
      className={cn("text-center text-xs text-muted-foreground", className)}
    >
      <a
        className="underline-offset-4 hover:underline"
        href={branding.attribution.url}
        rel="noreferrer"
        target="_blank"
      >
        {branding.attribution.text}
      </a>
    </footer>
  )
}
