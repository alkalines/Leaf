import { ApiKeys } from "./api-keys"

export type OrganizationApiKeysProps = {
  className?: string
  organizationId: string
  organizationSlug: string
}

/// API keys owned by an organization.
export function OrganizationApiKeys({
  className,
  organizationId,
}: OrganizationApiKeysProps) {
  return <ApiKeys className={className} organizationId={organizationId} />
}
