import { Fragment } from "react"

import { Card, CardContent } from "@/components/ui/card"
import { ItemGroup, ItemSeparator } from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { useMyInvitations } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { UserInvitationRow } from "./user-invitation-row"

export type UserInvitationsProps = {
  className?: string
}

/// Organization invitations addressed to the signed-in account.
export function UserInvitations({ className }: UserInvitationsProps) {
  const { t } = useTranslation()
  const invitations = useMyInvitations()
  const list = invitations.data ?? []

  return (
    <div className={className}>
      <div className="flex flex-col gap-3">
        <h2 className="truncate text-sm font-semibold">
          {t("auth.organization.invitations")}
        </h2>
        <Card className="p-0">
          <CardContent className="p-0">
            {invitations.isPending ? (
              <ItemGroup>
                <Skeleton className="m-4 h-10 w-full" />
              </ItemGroup>
            ) : list.length === 0 ? (
              <p className="p-4 text-sm text-muted-foreground">
                {t("auth.organization.noPending")}
              </p>
            ) : (
              <ItemGroup className="gap-0">
                {list.map((invitation, index) => (
                  <Fragment key={invitation.id}>
                    {index > 0 && <ItemSeparator />}
                    <UserInvitationRow invitation={invitation} />
                  </Fragment>
                ))}
              </ItemGroup>
            )}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
