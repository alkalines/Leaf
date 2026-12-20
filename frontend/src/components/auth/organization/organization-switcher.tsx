import { useNavigate } from "@tanstack/react-router"
import { useState } from "react"
import { toast } from "sonner"
import { UserMenuItems } from "@/components/auth/user/user-menu-items"
import { UserView } from "@/components/auth/user/user-view"
import { SidebarAccountTrigger } from "@/components/interface/sidebar"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useActiveOrganization,
  useOrganizations,
  useSetActiveOrganization,
} from "@/features/settings/hooks"
import { CreateOrganizationDialog } from "./create-organization-dialog"
import { OrganizationLogo } from "./organization-logo"
import { OrganizationMenuItems } from "./organization-menu"

/// The sidebar account menu. It sits at the bottom of the main sidebar, shows
/// the active organization (or Personal), and opens the single menu holding the
/// account actions and the radio list of organizations with create and manage
/// actions.
export function OrganizationSwitcher({ className }: { className?: string }) {
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const activeId = useActiveOrganization()
  const setActive = useSetActiveOrganization()
  const [open, setOpen] = useState(false)
  const [createOpen, setCreateOpen] = useState(false)

  const list = organizations.data ?? []
  const active =
    list.find((organization) => organization.id === activeId.data) ?? null
  const pending = organizations.isPending || activeId.isPending

  return (
    <>
      <DropdownMenu open={open} onOpenChange={setOpen}>
        <DropdownMenuTrigger asChild>
          <SidebarAccountTrigger
            aria-label="Account menu"
            className={className}
          >
            {pending ? (
              <Skeleton className="size-7 shrink-0 rounded-lg" />
            ) : (
              <OrganizationLogo
                organization={
                  active ?? {
                    name: "Personal",
                    logo: null,
                  }
                }
                size="sm"
              />
            )}
            <span className="min-w-0 flex-1">
              {pending ? (
                <Skeleton className="h-4 w-24" />
              ) : (
                <>
                  <span className="block truncate font-medium">
                    {active?.name ?? "Personal"}
                  </span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {active ? "Organization" : "Personal workspace"}
                  </span>
                </>
              )}
            </span>
          </SidebarAccountTrigger>
        </DropdownMenuTrigger>

        <DropdownMenuContent
          className="min-w-64"
          align="start"
          side="top"
          sideOffset={6}
        >
          <DropdownMenuLabel className="text-sm font-normal">
            <UserView />
          </DropdownMenuLabel>
          <DropdownMenuSeparator />
          <OrganizationMenuItems
            onNavigate={() => setOpen(false)}
            onOpenCreate={() => setCreateOpen(true)}
          />
          <DropdownMenuSeparator />
          <UserMenuItems onNavigate={() => setOpen(false)} />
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
