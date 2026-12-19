import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { BriefcaseBusiness } from "lucide-react"
import { acceptInvitation, listMyInvitations, rejectInvitation } from "@/client"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { FieldDescription } from "@/components/ui/field"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type AcceptInvitationPanelProps = {
  className?: string
  invitationId?: string
  redirectTo?: string
}

/// Accept or reject an organization invitation addressed to the signed-in user.
export function AcceptInvitationPanel({
  className,
  invitationId,
  redirectTo,
}: AcceptInvitationPanelProps) {
  const navigate = useNavigate()
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const invitations = useQuery({
    queryKey: ["invitations"],
    queryFn: async () => {
      const { data } = await listMyInvitations({ throwOnError: true })

      return data.data
    },
  })
  const accept = useMutation({
    mutationFn: async (id: string) => {
      await acceptInvitation({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["invitations"] })
      void navigate({ to: targetPath(redirectTo), replace: true })
    },
  })
  const reject = useMutation({
    mutationFn: async (id: string) => {
      await rejectInvitation({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["invitations"] })
      void navigate({ to: targetPath(redirectTo), replace: true })
    },
  })

  const invitation = invitations.data?.find((item) => item.id === invitationId)
  const failure = accept.error ?? reject.error ?? invitations.error
  const pending = accept.isPending || reject.isPending

  return (
    <Card
      className={cn("w-full max-w-lg gap-0 overflow-hidden p-0", className)}
    >
      <CardHeader className="grid justify-items-center gap-5 p-6 text-center">
        <div className="flex size-16 items-center justify-center rounded-full bg-muted/50">
          <BriefcaseBusiness aria-hidden="true" className="size-7" />
        </div>
        <div className="grid gap-1">
          <CardTitle className="max-w-full wrap-break-word text-xl font-semibold">
            {invitations.isPending ? (
              <Skeleton className="h-6 w-48" />
            ) : invitation ? (
              t("auth.accept.title")
            ) : (
              t("auth.accept.unavailableTitle")
            )}
          </CardTitle>
          <CardDescription>
            {invitation
              ? t("auth.accept.invitedAs", { role: invitation.role })
              : t("auth.accept.unavailable")}
          </CardDescription>
        </div>
      </CardHeader>

      <CardContent className="px-4 pb-6 sm:px-6">
        <div className="grid gap-5 rounded-lg bg-muted/50 p-5">
          {invitations.isPending ? (
            <Skeleton className="h-10 w-full" />
          ) : invitation ? (
            <>
              <FieldDescription>
                {invitation.email} · {t("auth.accept.expires")}{" "}
                {new Date(invitation.expires_at).toLocaleString()}
              </FieldDescription>
              {failure ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(failure)}
                </p>
              ) : null}
              <div className="flex flex-col gap-3 sm:flex-row">
                <Button
                  disabled={pending}
                  onClick={() => accept.mutate(invitation.id)}
                >
                  {t("auth.accept.accept")}
                </Button>
                <Button
                  disabled={pending}
                  onClick={() => reject.mutate(invitation.id)}
                  variant="outline"
                >
                  {t("auth.accept.decline")}
                </Button>
              </div>
            </>
          ) : (
            <>
              {failure ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(failure)}
                </p>
              ) : null}
              <Button asChild variant="outline">
                <Link to="/auth/sign-in">{t("auth.backToSignIn")}</Link>
              </Button>
            </>
          )}
        </div>
      </CardContent>
    </Card>
  )
}

/// Keep post-invitation navigation on this origin.
function targetPath(redirectTo: string | undefined): string {
  if (redirectTo?.startsWith("/") && !redirectTo.startsWith("//")) {
    return redirectTo
  }

  return "/"
}
