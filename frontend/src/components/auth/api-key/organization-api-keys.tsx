import { ApiKeys } from "./api-keys"

export type OrganizationApiKeysProps = {
  className?: string
}

/// API keys owned by an organization.
export function OrganizationApiKeys({ className }: OrganizationApiKeysProps) {
  return <ApiKeys className={className} />
}
