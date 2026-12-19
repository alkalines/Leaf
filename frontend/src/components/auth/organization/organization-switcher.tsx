import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { ChevronsUpDown } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useActiveOrganization,
  useOrganizations,
  useSetActiveOrganization,
} from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { CreateOrganizationDialog } from "./create-organization-dialog"
import { OrganizationLogo } from "./organization-logo"
import { OrganizationMenuItems } from "./organization-menu"

/// The sidebar organization switcher. It sits at the bottom of the main
/// sidebar, shows the active organization (or Personal), and opens the radio
/// list of organizations with create and manage actions.
export function OrganizationSwitcher({ className }: { className?: string }) {
  const { t } = useTranslation()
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
          <button
            type="button"
            aria-label={t("auth.organization.switch")}
            className={cn(
              "flex w-full min-w-0 items-center gap-2 rounded-lg border border-transparent px-2 py-2 text-left text-sm transition-colors hover:bg-muted focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none",
              className,
            )}
          >
            {pending ? (
              <Skeleton className="size-7 shrink-0 rounded-lg" />
            ) : (
              <OrganizationLogo
                organization={
                  active ?? {
                    name: t("auth.organization.personal"),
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
                    {active?.name ?? t("auth.organization.personal")}
                  </span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {active
                      ? t("auth.organization.label")
                      : t("auth.organization.personalWorkspace")}
                  </span>
                </>
              )}
            </span>
            <ChevronsUpDown className="size-4 shrink-0 text-muted-foreground" />
          </button>
        </DropdownMenuTrigger>

        <DropdownMenuContent
          className="min-w-56"
          align="start"
          side="top"
          sideOffset={6}
        >
          <OrganizationMenuItems
            onNavigate={() => setOpen(false)}
            onOpenCreate={() => setCreateOpen(true)}
          />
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
