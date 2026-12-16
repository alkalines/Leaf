import { cn } from "cn"
import { User2 } from "lucide-react"
import type { ReactNode } from "react"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Skeleton } from "@/components/ui/skeleton"
import { useSession } from "@/features/sessions/hooks"

export type PanelUserLike = {
  email?: string | null
  username?: string | null
  display_name?: string | null
  avatar?: string | null
}

export type UserAvatarProps = {
  className?: string
  fallback?: ReactNode
  isPending?: boolean
  user?: PanelUserLike
}

/// Display an account avatar from an explicit user or the current session.
export function UserAvatar({
  className,
  user,
  isPending,
  fallback,
}: UserAvatarProps) {
  const session = useSession()
  const pending = isPending || (!user && session.isPending)

  if (pending && !user) {
    return <Skeleton className={cn("size-8 rounded-full", className)} />
  }

  const resolved: PanelUserLike | undefined = user ?? session.data ?? undefined
  const label =
    resolved?.display_name ?? resolved?.username ?? resolved?.email ?? ""
  const initials = (
    resolved?.username ??
    resolved?.display_name ??
    resolved?.email ??
    ""
  )
    .slice(0, 2)
    .toUpperCase()
  const image = resolved?.avatar ?? undefined

  return (
    <Avatar
      className={cn(
        "size-8 rounded-full bg-muted text-sm text-foreground",
        className,
      )}
    >
      <AvatarImage src={image} alt={label} />
      <AvatarFallback className="text-muted-foreground!">
        {fallback || initials || <User2 className="size-4" />}
      </AvatarFallback>
    </Avatar>
  )
}
