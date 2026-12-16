import { cn } from "cn"
import type { ReactNode } from "react"
import { BrandingFooter, Brandmark } from "@/lib/branding"

/// Search parameters the auth screens understand.
export type AuthSearch = {
  redirectTo?: string
  token?: string
  invitationId?: string
}

const AUTH_SEARCH_KEYS = ["redirectTo", "token", "invitationId"] as const

/// Keep only the string search parameters an auth screen consumes.
export function validateAuthSearch(
  search: Record<string, unknown>,
): AuthSearch {
  const result: AuthSearch = {}

  for (const key of AUTH_SEARCH_KEYS) {
    const value = search[key]
    if (typeof value === "string") result[key] = value
  }

  return result
}

export type AuthLayoutProps = {
  children: ReactNode
  className?: string
}

/// Centered shell shared by every unauthenticated auth view.
export function AuthLayout({ children, className }: AuthLayoutProps) {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-6 bg-muted/30 p-6">
      <div className="flex flex-col items-center gap-2">
        <Brandmark />
      </div>

      <main className={cn("flex w-full max-w-sm justify-center", className)}>
        {children}
      </main>

      <BrandingFooter />
    </div>
  )
}
