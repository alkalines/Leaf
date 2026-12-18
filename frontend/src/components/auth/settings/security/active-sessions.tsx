import { cn } from "cn"
import { Monitor, Smartphone, X } from "lucide-react"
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
import {
  errorMessage,
  useDeviceSessions,
  useRevokeOtherSessions,
  useRevokeSession,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type ActiveSessionsProps = {
  className?: string
}

function isMobile(userAgent: string | null | undefined) {
  if (!userAgent) return false
  return /Mobi|Android|iPhone|iPad/i.test(userAgent)
}

/// The caller's device sessions with revoke controls.
export function ActiveSessions({ className }: ActiveSessionsProps) {
  const { t } = useTranslation()
  const sessions = useDeviceSessions()
  const revoke = useRevokeSession()
  const revokeOthers = useRevokeOtherSessions()
  const list = sessions.data ?? []
  const hasOthers = list.some((session) => !session.current)

  async function revokeOne(id: string) {
    try {
      await revoke.mutateAsync(id)
      toast.success(t("auth.security.sessionRevoked"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function revokeAllOthers() {
    try {
      await revokeOthers.mutateAsync()
      toast.success(t("auth.security.otherSessionsRevoked"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("auth.security.sessions")}
      </h2>
      <Card className={cn("gap-0 p-0", className)}>
        <CardContent className="p-0">
          {sessions.isPending ? (
            <div className="flex items-center gap-3 p-4">
              <Skeleton className="size-10 rounded-md" />
              <div className="flex flex-col gap-1">
                <Skeleton className="h-4 w-24" />
                <Skeleton className="h-3 w-40" />
              </div>
            </div>
          ) : list.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t("auth.security.noSessions")}
            </p>
          ) : (
            <div className="divide-y">
              {list.map((session) => (
                <Item key={session.id} className="border-0">
                  <ItemMedia variant="icon">
                    {isMobile(session.user_agent) ? (
                      <Smartphone />
                    ) : (
                      <Monitor />
                    )}
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      {session.name}
                      {session.current && (
                        <Badge variant="secondary">
                          {t("auth.security.current")}
                        </Badge>
                      )}
                    </ItemTitle>
                    <ItemDescription>
                      {[session.ip, session.last_active_at]
                        .filter(Boolean)
                        .join(" · ")}
                    </ItemDescription>
                  </ItemContent>
                  {!session.current && (
                    <ItemActions>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={t("auth.security.revokeSession", {
                          name: session.name,
                        })}
                        disabled={revoke.isPending}
                        onClick={() => void revokeOne(session.id)}
                      >
                        <X className="size-4" />
                      </Button>
                    </ItemActions>
                  )}
                </Item>
              ))}
            </div>
          )}
        </CardContent>
        {hasOthers && (
          <div className="flex justify-end border-t p-4">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={revokeOthers.isPending}
              onClick={() => void revokeAllOthers()}
            >
              {t("auth.security.revokeOthers")}
            </Button>
          </div>
        )}
      </Card>
    </div>
  )
}
