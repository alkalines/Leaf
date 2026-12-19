import type { AdminScreenView } from "@/client"
import { PageHeader, Surface } from "@/components/interface/primitives"
import { useSession } from "@/features/sessions/hooks"
import { hasPermission } from "./permissions"

/// One administrative screen contributed by an extension.
export function ExtensionAdminScreen({ screen }: { screen: AdminScreenView }) {
  const account = useSession().data
  const allowed =
    !screen.required_permission ||
    (account ? hasPermission(account, screen.required_permission) : false)

  if (!allowed) {
    return (
      <p role="alert" className="text-sm text-destructive">
        You do not have permission to view this screen.
      </p>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHeader title={screen.title} description={screen.route} />
      <Surface className="p-4 text-sm text-muted-foreground">
        {screen.asset_bundle
          ? `Provided by the extension bundle ${screen.asset_bundle}.`
          : "Provided by an extension."}
      </Surface>
    </div>
  )
}
