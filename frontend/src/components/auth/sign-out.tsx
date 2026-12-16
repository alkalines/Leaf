import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useRef } from "react"
import { Spinner } from "@/components/ui/spinner"
import { useLogout } from "@/features/sessions/hooks"

export type SignOutProps = {
  className?: string
}

/// Sign the current user out on mount and return to sign-in.
export function SignOut({ className }: SignOutProps) {
  const navigate = useNavigate()
  const logout = useLogout()
  const started = useRef(false)

  useEffect(() => {
    if (started.current) return
    started.current = true

    logout.mutate(undefined, {
      onSettled: () => {
        void navigate({ to: "/auth/sign-in", replace: true })
      },
    })
  }, [logout, navigate])

  return <Spinner className={cn("m-auto", className)} />
}
