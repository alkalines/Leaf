import type { ComponentType } from "react"
import { AcceptInvitationPanel } from "./accept-invitation-panel"
import type { AuthSearch } from "./auth-layout"
import { AuthRedirect } from "./auth-redirect"
import { AuthCallback, AuthError } from "./auth-result"
import { ForgotPassword } from "./forgot-password"
import { ResetLinkSent } from "./reset-link-sent"
import { ResetPassword } from "./reset-password"
import { SignIn } from "./sign-in"
import { SignOut } from "./sign-out"
import { SignUp } from "./sign-up"
import { TwoFactorChallenge } from "./two-factor/two-factor-challenge"
import { VerifyEmail } from "./verify-email"

export type AuthViewName =
  | "sign-in"
  | "sign-up"
  | "two-factor"
  | "forgot-password"
  | "reset-password"
  | "reset-link-sent"
  | "verify-email"
  | "sign-out"
  | "callback"
  | "error"
  | "redirect"
  | "accept-invitation"

const AUTH_VIEWS: Record<
  AuthViewName,
  ComponentType<{ className?: string } & AuthSearch>
> = {
  "sign-in": SignIn,
  "sign-up": SignUp,
  "two-factor": TwoFactorChallenge,
  "forgot-password": ForgotPassword,
  "reset-password": ResetPassword,
  "reset-link-sent": ResetLinkSent,
  "verify-email": VerifyEmail,
  "sign-out": SignOut,
  callback: AuthCallback,
  error: AuthError,
  redirect: AuthRedirect,
  "accept-invitation": AcceptInvitationPanel,
}

export type AuthProps = {
  className?: string
  path?: string
  view?: AuthViewName
} & AuthSearch

/// Render the auth view named by `view` or by the `/auth/<path>` segment.
export function Auth({ className, path, view, ...search }: AuthProps) {
  const resolved = view ?? (path as AuthViewName | undefined)

  if (!resolved) {
    throw new Error("Either `view` or `path` must be provided")
  }

  const View = AUTH_VIEWS[resolved]

  if (!View) {
    throw new Error(`Unknown auth view "${resolved}"`)
  }

  return <View {...search} className={className} />
}
