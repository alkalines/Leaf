import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useRef } from "react"
import { Spinner } from "@/components/ui/spinner"
import { useSession } from "@/features/sessions/hooks"

export type AuthRedirectProps = {
  className?: string
  redirectTo?: string
}

/// Redirect authenticated users to a validated same-origin target, or send
/// signed-out visitors through sign-in with the target preserved.
export function AuthRedirect({ className, redirectTo }: AuthRedirectProps) {
  const navigate = useNavigate()
  const session = useSession()
  const hasRedirected = useRef(false)
  const target =
    redirectTo?.startsWith("/") && !redirectTo.startsWith("//")
      ? redirectTo
      : "/"

  useEffect(() => {
    if (session.isPending || hasRedirected.current) return
    hasRedirected.current = true

    if (session.data) {
      void navigate({ to: target, replace: true })
      return
    }

    void navigate({
      to: "/auth/sign-in",
      search: target === "/" ? {} : { redirectTo: target },
      replace: true,
    })
  }, [session.isPending, session.data, target, navigate])

  return <Spinner className={cn("m-auto", className)} />
}
