import { Trash2 } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useOrganizationMembers,
  useRemoveOrganizationMember,
  useUpdateOrganizationMember,
} from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { UserAvatar } from "../user/user-avatar"

const ROLES = ["owner", "admin", "member"] as const

export type OrganizationMembersProps = {
  className?: string
  organizationId: string
}

/// Organization members with role changes and removal.
export function OrganizationMembers({
  className,
  organizationId,
}: OrganizationMembersProps) {
  const { t } = useTranslation()
  const members = useOrganizationMembers(organizationId)
  const updateRole = useUpdateOrganizationMember(organizationId)
  const remove = useRemoveOrganizationMember(organizationId)
  const [pendingUser, setPendingUser] = useState<string | null>(null)

  const list = members.data ?? []

  async function changeRole(userId: string, role: string) {
    setPendingUser(userId)
    try {
      await updateRole.mutateAsync({ userId, body: { role } })
      toast.success(t("auth.organization.memberRoleUpdated"))
    } catch (error) {
      toast.error(errorMessage(error))
    } finally {
      setPendingUser(null)
    }
  }

  async function removeOne(userId: string) {
    setPendingUser(userId)
    try {
      await remove.mutateAsync(userId)
      toast.success(t("auth.organization.memberRemoved"))
    } catch (error) {
      toast.error(errorMessage(error))
    } finally {
      setPendingUser(null)
    }
  }

  return (
    <div className={className}>
      <div className="mb-3 flex items-end justify-between gap-3">
        <h2 className="truncate text-sm font-semibold">
          {t("auth.organization.members")}
        </h2>
        <span className="text-xs text-muted-foreground">
          {list.length}{" "}
          {list.length === 1
            ? t("auth.organization.member")
            : t("auth.organization.membersCount")}
        </span>
      </div>
      <Card className="p-0">
        <CardContent className="p-0">
          {members.isPending ? (
            <div className="flex items-center gap-3 p-4">
              <Skeleton className="size-8 rounded-full" />
              <Skeleton className="h-4 w-40" />
            </div>
          ) : list.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t("auth.organization.noMembers")}
            </p>
          ) : (
            <div className="divide-y">
              {list.map((member) => (
                <Item key={member.user_id} className="border-0">
                  <ItemMedia variant="icon">
                    <UserAvatar user={{}} />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      <span className="font-mono text-xs">
                        {member.user_id}
                      </span>
                      <Badge variant="secondary">{member.role}</Badge>
                    </ItemTitle>
                    <ItemDescription>
                      {t("auth.organization.joined")}{" "}
                      {new Date(member.joined_at).toLocaleDateString(
                        undefined,
                        {
                          dateStyle: "medium",
                        },
                      )}
                    </ItemDescription>
                  </ItemContent>
                  <ItemActions className="flex-wrap">
                    <div className="flex gap-1">
                      {ROLES.map((role) => (
                        <Button
                          key={role}
                          type="button"
                          variant={member.role === role ? "default" : "outline"}
                          size="xs"
                          disabled={pendingUser === member.user_id}
                          onClick={() => void changeRole(member.user_id, role)}
                        >
                          {role}
                        </Button>
                      ))}
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      aria-label={t("auth.organization.removeMember")}
                      disabled={pendingUser === member.user_id}
                      onClick={() => void removeOne(member.user_id)}
                    >
                      <Trash2 className="size-4" />
                    </Button>
                  </ItemActions>
                </Item>
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
