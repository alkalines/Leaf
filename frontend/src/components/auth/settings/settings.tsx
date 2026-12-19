import { cn } from "cn"
import { OrganizationsSettings } from "@/components/auth/organization/organizations-settings"
import { Appearance } from "@/components/auth/theme/appearance"
import { AccountSettings } from "./account/account-settings"
import { ActivitySettings } from "./account/activity-settings"
import { SecuritySettings } from "./security/security-settings"

export type SettingsView =
  "account" | "security" | "appearance" | "organizations" | "activity"

export type SettingsProps = {
  className?: string
  path?: string
  view?: SettingsView
  hideNav?: boolean
}

const VALID: Record<string, SettingsView> = {
  account: "account",
  security: "security",
  appearance: "appearance",
  organizations: "organizations",
  activity: "activity",
}

/// Account settings content for one view. Navigation lives in the settings
/// layout as ordinary links instead of tabs.
export function Settings({ className, view, path }: SettingsProps) {
  const currentView = view ?? (path ? VALID[path] : undefined)

  if (!currentView) {
    throw new Error(
      `[Leaf] Unknown settings path "${path}". Valid paths are: account, security, appearance, organizations, activity`,
    )
  }

  return (
    <div className={cn("w-full", className)}>
      {currentView === "account" ? <AccountSettings /> : null}
      {currentView === "security" ? <SecuritySettings /> : null}
      {currentView === "appearance" ? <Appearance /> : null}
      {currentView === "organizations" ? <OrganizationsSettings /> : null}
      {currentView === "activity" ? <ActivitySettings /> : null}
    </div>
  )
}
