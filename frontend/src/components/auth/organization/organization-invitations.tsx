import { Mail } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Item,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useInviteOrganizationMember,
  useOrganizationInvitations,
} from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"

const ROLES = ["admin", "member"] as const

export type OrganizationInvitationsProps = {
  className?: string
  organizationId: string
}

/// Pending organization invitations and an invite form.
export function OrganizationInvitations({
  className,
  organizationId,
}: OrganizationInvitationsProps) {
  const { t } = useTranslation()
  const invitations = useOrganizationInvitations(organizationId)
  const invite = useInviteOrganizationMember(organizationId)
  const [email, setEmail] = useState("")
  const [role, setRole] = useState("member")

  const list = invitations.data ?? []

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await invite.mutateAsync({ email: email.trim(), role })
      setEmail("")
      toast.success(t("auth.organization.invitationSent"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div className={className}>
      <h2 className="mb-3 text-sm font-semibold">
        {t("auth.organization.invitations")}
      </h2>
      <Card className="p-0">
        <CardContent className="p-0">
          {invitations.isPending ? (
            <div className="p-4">
              <Skeleton className="h-10 w-full" />
            </div>
          ) : list.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t("auth.organization.noPending")}
            </p>
          ) : (
            <div className="divide-y">
              {list.map((invitation) => (
                <Item key={invitation.id} className="border-0">
                  <ItemMedia variant="icon">
                    <Mail />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      {invitation.email}
                      <Badge variant="secondary">{invitation.role}</Badge>
                    </ItemTitle>
                    <ItemDescription>
                      {t("auth.organization.expires")}{" "}
                      {new Date(invitation.expires_at).toLocaleDateString(
                        undefined,
                        { dateStyle: "medium" },
                      )}
                    </ItemDescription>
                  </ItemContent>
                </Item>
              ))}
            </div>
          )}
        </CardContent>
        <CardFooter>
          <form
            onSubmit={submit}
            className="flex w-full flex-wrap items-end gap-2"
          >
            <Field className="min-w-48 flex-1">
              <FieldLabel htmlFor="invite-email">
                {t("common.email")}
              </FieldLabel>
              <Input
                id="invite-email"
                type="email"
                value={email}
                disabled={invite.isPending}
                onChange={(event) => setEmail(event.target.value)}
                required
              />
            </Field>
            <Field className="w-32">
              <FieldLabel htmlFor="invite-role">{t("common.role")}</FieldLabel>
              <Select
                value={role}
                onValueChange={setRole}
                disabled={invite.isPending}
              >
                <SelectTrigger id="invite-role" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {ROLES.map((option) => (
                    <SelectItem key={option} value={option}>
                      {option}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Button type="submit" size="sm" disabled={invite.isPending}>
              {t("auth.organization.invite")}
            </Button>
          </form>
        </CardFooter>
      </Card>
    </div>
  )
}
