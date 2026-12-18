import { createFileRoute, useRouterState } from "@tanstack/react-router"
import { ExtensionAdminScreen } from "@/components/admin/extension-screens"
import { useExtensionPoints } from "@/lib/extensions"
import { useTranslation } from "@/lib/i18n"

/// Extension administrative screens live at the route the extension declares.
export const Route = createFileRoute("/_app/$")({
  component: ExtensionRoute,
})

function ExtensionRoute() {
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  })
  const { adminScreens } = useExtensionPoints()
  const { t } = useTranslation()
  const screen = adminScreens.find((item) => item.route === pathname)

  if (!screen) {
    return (
      <div className="flex flex-col gap-2">
        <h1 className="text-xl font-semibold">{t("notFound.title")}</h1>
        <p className="text-sm text-muted-foreground">
          {t("notFound.description")}
        </p>
      </div>
    )
  }

  return <ExtensionAdminScreen screen={screen} />
}
