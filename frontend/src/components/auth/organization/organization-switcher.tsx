import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import {
  ChevronsUpDown,
  PlusCircle,
  Settings as SettingsIcon,
} from "lucide-react"
import { type ComponentProps, type ReactElement, useState } from "react"
import { toast } from "sonner"
import { buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useActiveOrganization,
  useClearActiveOrganization,
  useOrganizations,
  useSetActiveOrganization,
} from "@/features/settings/hooks"
import { CreateOrganizationDialog } from "./create-organization-dialog"
import { OrganizationView } from "./organization-view"

export type OrganizationSwitcherProps = {
  className?: string
  align?: "center" | "end" | "start"
  side?: "top" | "right" | "bottom" | "left"
  sideOffset?: number
  trigger?: ReactElement<ComponentProps<typeof DropdownMenuTrigger>>
  hideCreate?: boolean
  hideSettings?: boolean
}

/// Dropdown for switching the active organization and creating a new one.
export function OrganizationSwitcher({
  className,
  align,
  side,
  sideOffset,
  hideCreate,
  hideSettings,
  trigger,
}: OrganizationSwitcherProps) {
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const activeId = useActiveOrganization()
  const setActive = useSetActiveOrganization()
  const clearActive = useClearActiveOrganization()
  const [createOpen, setCreateOpen] = useState(false)
  const [dropdownOpen, setDropdownOpen] = useState(false)

  const list = organizations.data ?? []
  const active =
    list.find((organization) => organization.id === activeId.data) ?? null
  const others = list.filter((organization) => organization.id !== active?.id)
  const pending = organizations.isPending || activeId.isPending

  async function select(organizationId: string | null) {
    setDropdownOpen(false)
    try {
      if (organizationId === null) {
        await clearActive.mutateAsync()
        await navigate({ to: "/" })
        return
      }
      await setActive.mutateAsync(organizationId)
      const organization = list.find((item) => item.id === organizationId)
      if (organization) {
        await navigate({
          to: "/organization/$slug/$view",
          params: { slug: organization.slug, view: "settings" },
        })
      }
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <>
      <DropdownMenu open={dropdownOpen} onOpenChange={setDropdownOpen}>
        {trigger ?? (
          <DropdownMenuTrigger
            className={cn(
              buttonVariants({ variant: "ghost" }),
              "h-auto p-2 text-left",
              className,
            )}
            disabled={pending}
          >
            {pending ? (
              <OrganizationView isPending hideRole hideSlug />
            ) : active ? (
              <OrganizationView hideRole hideSlug organization={active} />
            ) : (
              <OrganizationView
                hideRole
                hideSlug
                organization={{ name: "Personal" }}
              />
            )}
            <ChevronsUpDown className="size-4 shrink-0 text-muted-foreground" />
          </DropdownMenuTrigger>
        )}

        <DropdownMenuContent
          align={align}
          side={side}
          sideOffset={sideOffset}
          className="min-w-64 max-w-svw"
        >
          <DropdownMenuLabel>Organizations</DropdownMenuLabel>

          {active ? (
            <div className="flex items-center justify-between gap-2 p-2">
              <OrganizationView hideRole hideSlug organization={active} />
              {!hideSettings && (
                <button
                  type="button"
                  className={cn(
                    buttonVariants({ variant: "outline", size: "sm" }),
                  )}
                  onClick={() => {
                    setDropdownOpen(false)
                    void navigate({
                      to: "/organization/$slug/$view",
                      params: { slug: active.slug, view: "settings" },
                    })
                  }}
                >
                  <SettingsIcon className="text-muted-foreground" />
                  Manage
                </button>
              )}
            </div>
          ) : null}

          {active ? (
            <DropdownMenuItem onClick={() => void select(null)}>
              <OrganizationView
                hideRole
                hideSlug
                organization={{ name: "Personal" }}
              />
            </DropdownMenuItem>
          ) : null}
          {others.map((organization) => (
            <DropdownMenuItem
              key={organization.id}
              onClick={() => void select(organization.id)}
            >
              <OrganizationView hideRole hideSlug organization={organization} />
            </DropdownMenuItem>
          ))}

          {!hideCreate && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                onClick={() => {
                  setDropdownOpen(false)
                  setCreateOpen(true)
                }}
              >
                <PlusCircle className="text-muted-foreground" />
                Create organization
              </DropdownMenuItem>
            </>
          )}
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
