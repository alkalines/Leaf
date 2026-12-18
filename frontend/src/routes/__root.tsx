import type { QueryClient } from "@tanstack/react-query"
import {
  createRootRouteWithContext,
  Link,
  Outlet,
} from "@tanstack/react-router"
import type { ReactNode } from "react"
import { Toaster } from "@/components/ui/sonner"
import { BrandingProvider, useBranding } from "@/lib/branding"
import { ExtensionPointsProvider } from "@/lib/extensions"
import { LanguageProvider, useTranslation } from "@/lib/i18n"
import { RenderHookProvider } from "@/lib/render-hooks"
import { PanelThemeProvider } from "@/lib/theme"

/// What every route receives: the query client, so the guard reads the session
/// before the layout renders and the screens share one cache.
export type RouterContext = {
  queryClient: QueryClient
}

export const Route = createRootRouteWithContext<RouterContext>()({
  component: RootLayout,
  notFoundComponent: NotFound,
})

function RootLayout() {
  return (
    <BrandingProvider>
      <LanguageProvider>
        <ExtensionPointsProvider>
          <RenderHookProvider>
            <ThemedShell>
              <Outlet />
              <Toaster />
            </ThemedShell>
          </RenderHookProvider>
        </ExtensionPointsProvider>
      </LanguageProvider>
    </BrandingProvider>
  )
}

function ThemedShell({ children }: { children: ReactNode }) {
  const { branding } = useBranding()

  return <PanelThemeProvider branding={branding}>{children}</PanelThemeProvider>
}

function NotFound() {
  const { t } = useTranslation()

  return (
    <main className="flex h-screen flex-col items-center justify-center gap-3">
      <h1 className="text-2xl font-semibold">{t("notFound.title")}</h1>
      <p className="text-sm text-muted-foreground">
        {t("notFound.description")}
      </p>
      <Link to="/" className="text-sm underline underline-offset-4">
        {t("notFound.back")}
      </Link>
    </main>
  )
}
