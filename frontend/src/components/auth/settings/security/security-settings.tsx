import { cn } from "cn"
import { ApiKeys } from "@/components/auth/api-key/api-keys"
import { Passkeys } from "@/components/auth/settings/security/passkeys"
import { TwoFactorSettings } from "@/components/auth/two-factor/two-factor-settings"
import { ActiveSessions } from "./active-sessions"
import { ChangePassword } from "./change-password"
import { LinkedAccounts } from "./linked-accounts"

export type SecuritySettingsProps = {
  className?: string
}

/// Security settings cards: password, two-factor, passkeys, API keys,
/// linked identities, and device sessions.
export function SecuritySettings({ className }: SecuritySettingsProps) {
  return (
    <div className={cn("flex w-full flex-col gap-4 md:gap-6", className)}>
      <ChangePassword />
      <TwoFactorSettings />
      <Passkeys />
      <ApiKeys />
      <LinkedAccounts />
      <ActiveSessions />
    </div>
  )
}
