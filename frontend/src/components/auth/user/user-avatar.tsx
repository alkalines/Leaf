import { cn } from "cn"
import type { ReactNode } from "react"
import { GeneratedAvatar } from "@/components/auth/generated-avatar"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Skeleton } from "@/components/ui/skeleton"
import { useSession } from "@/features/sessions/hooks"

export type PanelUserLike = {
  id?: string | null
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
///
/// An uploaded image wins; otherwise the fallback is a deterministic Boring
/// Avatars geometric avatar seeded by the account identity.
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
  const seed =
    resolved?.id ??
    resolved?.email ??
    resolved?.username ??
    (label || "account")
  const image = resolved?.avatar ?? undefined

  return (
    <Avatar
      className={cn(
        "size-8 rounded-full bg-muted text-sm text-foreground",
        className,
      )}
    >
      <AvatarImage src={image} alt={label} />
      <AvatarFallback className="bg-muted! p-0">
        {fallback || <GeneratedAvatar name={seed} label={label || "Account"} />}
      </AvatarFallback>
    </Avatar>
  )
}
