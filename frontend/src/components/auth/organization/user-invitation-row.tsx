import { Check, Clock, X } from "lucide-react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Item, ItemActions, ItemMedia } from "@/components/ui/item"
import {
  useAcceptInvitation,
  useRejectInvitation,
} from "@/features/settings/hooks"
import { errorMessage } from "@/lib/api"
import { InvitationSummary } from "./invitation-summary"

export type UserInvitation = {
  id: string
  email: string
  role: string
  expires_at: string
}

export type UserInvitationRowProps = {
  invitation: UserInvitation
}

/// Single invitation row with accept/reject actions for the current user.
export function UserInvitationRow({ invitation }: UserInvitationRowProps) {
  const accept = useAcceptInvitation()
  const reject = useRejectInvitation()
  const pending = accept.isPending || reject.isPending

  async function acceptOne() {
    try {
      await accept.mutateAsync(invitation.id)
      toast.success("Invitation accepted.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function rejectOne() {
    try {
      await reject.mutateAsync(invitation.id)
      toast.success("Invitation rejected.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <Item>
      <ItemMedia variant="icon">
        <Clock />
      </ItemMedia>
      <InvitationSummary invitation={invitation} withTime />
      <ItemActions>
        <Button
          variant="outline"
          size="sm"
          disabled={pending}
          onClick={() => void acceptOne()}
        >
          <Check />
          Accept
        </Button>
        <Button
          variant="outline"
          size="icon"
          className="size-8 text-destructive"
          disabled={pending}
          onClick={() => void rejectOne()}
          aria-label="Reject invitation"
        >
          <X />
        </Button>
      </ItemActions>
    </Item>
  )
}
