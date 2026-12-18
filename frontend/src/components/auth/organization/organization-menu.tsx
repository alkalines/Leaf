import { useNavigate } from "@tanstack/react-router"
import { PlusCircle, Settings as SettingsIcon } from "lucide-react"
import { toast } from "sonner"
import {
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
} from "@/components/ui/dropdown-menu"
import { Skeleton } from "@/components/ui/skeleton"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useActiveOrganization,
  useClearActiveOrganization,
  useOrganizations,
  useSetActiveOrganization,
} from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { OrganizationView } from "./organization-view"

const PERSONAL = "personal"

export type OrganizationMenuItemsProps = {
  hideCreate?: boolean
  hideSettings?: boolean
  onOpenCreate: () => void
  onNavigate: () => void
}

/// Organization switcher rendered inside the sidebar user menu.
export function OrganizationMenuItems({
  hideCreate,
  hideSettings,
  onOpenCreate,
  onNavigate,
}: OrganizationMenuItemsProps) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const activeId = useActiveOrganization()
  const setActive = useSetActiveOrganization()
  const clearActive = useClearActiveOrganization()

  const list = organizations.data ?? []
  const active =
    list.find((organization) => organization.id === activeId.data) ?? null
  const pending = organizations.isPending || activeId.isPending

  async function select(value: string) {
    onNavigate()
    try {
      if (value === PERSONAL) {
        await clearActive.mutateAsync()
        await navigate({ to: "/" })
        return
      }

      await setActive.mutateAsync(value)
      const organization = list.find((item) => item.id === value)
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

  if (pending) {
    return (
      <DropdownMenuGroup>
        <DropdownMenuLabel>
          {t("auth.organization.organizations")}
        </DropdownMenuLabel>
        <div className="flex items-center gap-2 px-2 py-1.5">
          <Skeleton className="h-4 w-24" />
        </div>
      </DropdownMenuGroup>
    )
  }

  return (
    <DropdownMenuGroup>
      <DropdownMenuLabel>
        {t("auth.organization.organizations")}
      </DropdownMenuLabel>
      <DropdownMenuRadioGroup
        value={active?.id ?? PERSONAL}
        onValueChange={(value) => void select(value)}
      >
        <DropdownMenuRadioItem value={PERSONAL}>
          <OrganizationView
            hideRole
            hideSlug
            organization={{ name: t("auth.organization.personal") }}
          />
        </DropdownMenuRadioItem>
        {list.map((organization) => (
          <DropdownMenuRadioItem key={organization.id} value={organization.id}>
            <OrganizationView hideRole hideSlug organization={organization} />
          </DropdownMenuRadioItem>
        ))}
      </DropdownMenuRadioGroup>

      {active && !hideSettings ? (
        <DropdownMenuItem
          onClick={() => {
            onNavigate()
            void navigate({
              to: "/organization/$slug/$view",
              params: { slug: active.slug, view: "settings" },
            })
          }}
        >
          <SettingsIcon className="text-muted-foreground" />
          {t("auth.organization.manageOrganization")}
        </DropdownMenuItem>
      ) : null}

      {!hideCreate ? (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem
            onClick={() => {
              onNavigate()
              onOpenCreate()
            }}
          >
            <PlusCircle className="text-muted-foreground" />
            {t("auth.organization.create")}
          </DropdownMenuItem>
        </>
      ) : null}
    </DropdownMenuGroup>
  )
}
