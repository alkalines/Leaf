import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { Briefcase, Palette, Shield, User2 } from "lucide-react"
import { OrganizationsSettings } from "@/components/auth/organization/organizations-settings"
import { Appearance } from "@/components/auth/theme/appearance"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { AccountSettings } from "./account/account-settings"
import { SecuritySettings } from "./security/security-settings"

export type SettingsView =
  "account" | "security" | "appearance" | "organizations"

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
}

/// Settings tabs for account, security, appearance, and organizations.
export function Settings({ className, view, path, hideNav }: SettingsProps) {
  const navigate = useNavigate()
  const currentView = view ?? (path ? VALID[path] : undefined)

  if (!currentView) {
    throw new Error(
      `[Leaf] Unknown settings path "${path}". Valid paths are: account, security, appearance, organizations`,
    )
  }

  function go(next: SettingsView) {
    void navigate({ to: `/settings/${next}` })
  }

  return (
    <Tabs
      value={currentView}
      className={cn("w-full gap-4 md:gap-6", className)}
    >
      <div className={cn("no-scrollbar overflow-x-auto", hideNav && "hidden")}>
        <TabsList
          aria-label="Settings"
          className="h-auto flex-wrap justify-start"
        >
          <TabsTrigger
            value="account"
            className="flex-none gap-1"
            onClick={() => go("account")}
          >
            <User2 className="text-muted-foreground" />
            Account
          </TabsTrigger>
          <TabsTrigger
            value="security"
            className="flex-none gap-1"
            onClick={() => go("security")}
          >
            <Shield className="text-muted-foreground" />
            Security
          </TabsTrigger>
          <TabsTrigger
            value="appearance"
            className="flex-none gap-1"
            onClick={() => go("appearance")}
          >
            <Palette className="text-muted-foreground" />
            Appearance
          </TabsTrigger>
          <TabsTrigger
            value="organizations"
            className="flex-none gap-1"
            onClick={() => go("organizations")}
          >
            <Briefcase className="text-muted-foreground" />
            Organizations
          </TabsTrigger>
        </TabsList>
      </div>

      <TabsContent value="account" tabIndex={-1}>
        <AccountSettings />
      </TabsContent>
      <TabsContent value="security" tabIndex={-1}>
        <SecuritySettings />
      </TabsContent>
      <TabsContent value="appearance" tabIndex={-1}>
        <Appearance />
      </TabsContent>
      <TabsContent value="organizations" tabIndex={-1}>
        <OrganizationsSettings />
      </TabsContent>
    </Tabs>
  )
}
