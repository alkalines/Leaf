import { cn } from "cn"
import type { ComponentProps } from "react"
import { OrganizationApiKeys } from "@/components/auth/api-key/organization-api-keys"
import { OrganizationSsoProviders } from "@/components/auth/sso/organization-sso-providers"
import { useSession } from "@/features/sessions/hooks"
import { OrganizationDangerZone } from "./organization-danger-zone"
import { OrganizationProfile } from "./organization-profile"

export type OrganizationSettingsProps = {
  className?: string
  organizationId: string
  organizationSlug: string
}

/// Organization settings: profile, API keys, SSO providers, danger zone.
export function OrganizationSettings({
  className,
  organizationId,
  organizationSlug,
  ...props
}: OrganizationSettingsProps & ComponentProps<"div">) {
  const session = useSession()
  const permissions = session.data?.permissions ?? []
  const canManageSso =
    permissions.includes("root admin") ||
    permissions.includes("sso list") ||
    permissions.includes("sso create")

  return (
    <div className={cn("flex flex-col gap-4 md:gap-6", className)} {...props}>
      <OrganizationProfile
        organizationId={organizationId}
        organizationSlug={organizationSlug}
      />
      <OrganizationApiKeys
        organizationId={organizationId}
        organizationSlug={organizationSlug}
      />
      {canManageSso ? (
        <OrganizationSsoProviders
          organizationId={organizationId}
          organizationSlug={organizationSlug}
        />
      ) : null}
      <OrganizationDangerZone
        organizationId={organizationId}
        organizationSlug={organizationSlug}
      />
    </div>
  )
}
