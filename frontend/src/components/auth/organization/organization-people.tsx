import { cn } from "cn"
import type { ComponentProps } from "react"
import { OrganizationInvitations } from "./organization-invitations"
import { OrganizationMembers } from "./organization-members"

export type OrganizationPeopleProps = {
  className?: string
  organizationId: string
}

/// Organization people: members table and pending invitations.
export function OrganizationPeople({
  className,
  organizationId,
  ...props
}: OrganizationPeopleProps & ComponentProps<"div">) {
  return (
    <div className={cn("flex flex-col gap-4 md:gap-6", className)} {...props}>
      <OrganizationMembers organizationId={organizationId} />
      <OrganizationInvitations organizationId={organizationId} />
    </div>
  )
}
