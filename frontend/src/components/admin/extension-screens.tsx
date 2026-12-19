import type { AdminScreenView } from "@/client"
import { PageHeader, Surface } from "@/components/interface/primitives"
import { useSession } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { hasPermission } from "./permissions"

/// One administrative screen contributed by an extension.
export function ExtensionAdminScreen({ screen }: { screen: AdminScreenView }) {
  const { t } = useTranslation()
  const account = useSession().data
  const allowed =
    !screen.required_permission ||
    (account ? hasPermission(account, screen.required_permission) : false)

  if (!allowed) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {t("admin.platform.extensionScreenDenied")}
      </p>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader title={screen.title} description={screen.route} />
      <Surface className="p-4 text-sm text-muted-foreground">
        {screen.asset_bundle
          ? t("admin.platform.extensionProvidedBy", {
              bundle: screen.asset_bundle,
            })
          : t("admin.platform.extensionProvided")}
      </Surface>
    </div>
  )
}
