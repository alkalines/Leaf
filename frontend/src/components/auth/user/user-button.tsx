import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { ChevronsUpDown, LogOut, Settings } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { CreateOrganizationDialog } from "@/components/auth/organization/create-organization-dialog"
import { OrganizationMenuItems } from "@/components/auth/organization/organization-menu"
import { ThemeToggleItem } from "@/components/auth/theme/theme-toggle-item"
import { buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { errorMessage, useLogout, useSession } from "@/features/sessions/hooks"
import { useSetActiveOrganization } from "@/features/settings/hooks"
import { UserAvatar } from "./user-avatar"
import { UserView } from "./user-view"

export type UserButtonProps = {
  className?: string
  align?: "center" | "end" | "start"
  side?: "top" | "right" | "bottom" | "left"
  sideOffset?: number
  size?: "icon" | "default"
  variant?: "ghost" | "outline"
  hideSettings?: boolean
}

/// Account dropdown with organization switching, settings, theme switching,
/// and sign out.
export function UserButton({
  className,
  align,
  side,
  sideOffset,
  size = "default",
  variant = "ghost",
  hideSettings,
}: UserButtonProps) {
  const navigate = useNavigate()
  const logout = useLogout()
  const session = useSession()
  const setActive = useSetActiveOrganization()
  const [menuOpen, setMenuOpen] = useState(false)
  const [createOpen, setCreateOpen] = useState(false)

  async function signOut() {
    try {
      await logout.mutateAsync()
    } finally {
      await navigate({ to: "/auth/sign-in" })
    }
  }

  return (
    <>
      <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
        <DropdownMenuTrigger
          aria-label={size === "icon" ? "Account" : undefined}
          className={
            size === "icon"
              ? cn(
                  buttonVariants({ variant, size: "icon" }),
                  "rounded-full",
                  className,
                )
              : cn(
                  buttonVariants({ variant, size: "lg" }),
                  "h-auto py-2.5 font-normal",
                  className,
                )
          }
        >
          {size === "icon" ? (
            <UserAvatar className="size-8" />
          ) : (
            <>
              <UserView />
              <ChevronsUpDown className="ml-auto size-4" />
            </>
          )}
        </DropdownMenuTrigger>

        <DropdownMenuContent
          className="max-w-[48svw] min-w-40 md:min-w-56"
          side={side}
          sideOffset={sideOffset}
          align={align}
        >
          <DropdownMenuLabel className="text-sm font-normal">
            <UserView />
          </DropdownMenuLabel>
          <DropdownMenuSeparator />

          <OrganizationMenuItems
            hideSettings={hideSettings}
            onNavigate={() => setMenuOpen(false)}
            onOpenCreate={() => setCreateOpen(true)}
          />

          <DropdownMenuSeparator />

          {!hideSettings && (
            <DropdownMenuItem asChild>
              <button
                type="button"
                className="flex w-full items-center gap-2"
                onClick={() => void navigate({ to: "/settings/account" })}
              >
                <Settings className="text-muted-foreground" />
                Settings
              </button>
            </DropdownMenuItem>
          )}

          <ThemeToggleItem />

          <DropdownMenuSeparator />

          <DropdownMenuItem
            disabled={logout.isPending || session.isPending}
            onClick={() => void signOut()}
          >
            <LogOut className="text-muted-foreground" />
            Sign out
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <CreateOrganizationDialog
        open={createOpen}
        onOpenChange={setCreateOpen}
        onCreated={(organization) => {
          void (async () => {
            try {
              await setActive.mutateAsync(organization.id)
              await navigate({
                to: "/organization/$slug/$view",
                params: { slug: organization.slug, view: "settings" },
              })
            } catch (error) {
              toast.error(errorMessage(error))
            }
          })()
        }}
      />
    </>
  )
}
