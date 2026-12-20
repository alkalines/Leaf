import { Badge } from "@/components/ui/badge"
import { ItemContent, ItemDescription, ItemTitle } from "@/components/ui/item"

export type InvitationSummaryData = {
  email: string
  role: string
  expires_at: string
}

/// The email, role badge, and expiry shared by an invitation row and the
/// organization's pending invitations list.
export function InvitationSummary({
  invitation,
  withTime = false,
}: {
  invitation: InvitationSummaryData
  withTime?: boolean
}) {
  const expires = new Date(invitation.expires_at)
  const formatted = withTime
    ? expires.toLocaleString(undefined, {
        dateStyle: "medium",
        timeStyle: "short",
      })
    : expires.toLocaleDateString(undefined, { dateStyle: "medium" })

  return (
    <ItemContent>
      <ItemTitle>
        {invitation.email}
        <Badge variant="secondary">{invitation.role}</Badge>
      </ItemTitle>
      <ItemDescription>Expires {formatted}</ItemDescription>
    </ItemContent>
  )
}
