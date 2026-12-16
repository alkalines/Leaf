import { cn } from "cn"
import { Skeleton } from "@/components/ui/skeleton"
import { useSession } from "@/features/sessions/hooks"
import { type PanelUserLike, UserAvatar } from "./user-avatar"

export type UserViewProps = {
  className?: string
  isPending?: boolean
  hideSubtitle?: boolean
  user?: PanelUserLike
}

/// Compact user row: avatar, primary label, and optional email subtitle.
export function UserView({
  className,
  isPending,
  hideSubtitle = false,
  user,
}: UserViewProps) {
  const session = useSession()
  const pending = isPending || (!user && session.isPending)
  const resolved: PanelUserLike | undefined = user ?? session.data ?? undefined

  if (pending && !user) {
    return (
      <div className={cn("flex min-w-0 items-center gap-2", className)}>
        <UserAvatar isPending />
        <div className="grid flex-1 gap-1 text-left text-sm">
          <Skeleton className="h-4 w-24" />
          {!hideSubtitle && <Skeleton className="h-3 w-32" />}
        </div>
      </div>
    )
  }

  const primary =
    resolved?.display_name ?? resolved?.username ?? resolved?.email ?? "Account"
  const subtitle = resolved?.email

  return (
    <div className={cn("flex min-w-0 items-center gap-2", className)}>
      <UserAvatar user={resolved} />
      <div className="grid min-w-0 flex-1 text-left text-sm/tight">
        <span className="truncate font-medium text-foreground">{primary}</span>
        {!hideSubtitle && subtitle && primary !== subtitle && (
          <span className="truncate text-xs text-muted-foreground">
            {subtitle}
          </span>
        )}
      </div>
    </div>
  )
}
