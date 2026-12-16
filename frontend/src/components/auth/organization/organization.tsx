import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { ShieldCheck, User2 } from "lucide-react"
import { useEffect, useMemo } from "react"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { useOrganizations } from "@/features/settings/hooks"
import { OrganizationPeople } from "./organization-people"
import { OrganizationRoles } from "./organization-roles"
import { OrganizationSettings } from "./organization-settings"

export type OrganizationView = "settings" | "people" | "roles"

export type OrganizationProps = {
  className?: string
  hideNav?: boolean
  path?: string
  view?: OrganizationView | (string & Record<never, never>)
  organizationSlug?: string
}

const VALID: Record<string, OrganizationView> = {
  settings: "settings",
  people: "people",
  roles: "roles",
}

/// Organization management shell with settings, people, and roles tabs.
export function Organization({
  className,
  hideNav,
  path,
  view,
  organizationSlug,
}: OrganizationProps) {
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const currentView = view ?? (path ? VALID[path] : undefined)

  const organization = useMemo(() => {
    const list = organizations.data ?? []
    if (organizationSlug) {
      return list.find((item) => item.slug === organizationSlug) ?? null
    }

    return list[0] ?? null
  }, [organizations.data, organizationSlug])

  useEffect(() => {
    if (!organizations.isPending && !organization) {
      void navigate({ to: "/settings/organizations", replace: true })
    }
  }, [navigate, organization, organizations.isPending])

  if (!currentView) {
    throw new Error(
      `[Leaf] Unknown organization path "${path}". Valid paths are: settings, people, roles`,
    )
  }

  if (organizations.isPending) {
    return (
      <div className={cn("flex w-full flex-col gap-4", className)}>
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-40 w-full" />
      </div>
    )
  }

  if (!organization) return null

  function go(next: OrganizationView) {
    void navigate({
      to: "/organization/$slug/$view",
      params: { slug: organization?.slug ?? "", view: next },
    })
  }

  return (
    <Tabs
      value={currentView}
      className={cn("w-full gap-4 md:gap-6", className)}
    >
      <div className={cn("no-scrollbar overflow-x-auto", hideNav && "hidden")}>
        <TabsList
          aria-label="Organization"
          className="h-auto flex-wrap justify-start"
        >
          <TabsTrigger
            value="settings"
            className="flex-none gap-1"
            onClick={() => go("settings")}
          >
            Settings
          </TabsTrigger>
          <TabsTrigger
            value="people"
            className="flex-none gap-1"
            onClick={() => go("people")}
          >
            <User2 className="text-muted-foreground" />
            People
          </TabsTrigger>
          <TabsTrigger
            value="roles"
            className="flex-none gap-1"
            onClick={() => go("roles")}
          >
            <ShieldCheck className="text-muted-foreground" />
            Roles
          </TabsTrigger>
        </TabsList>
      </div>

      <TabsContent value="settings" tabIndex={-1}>
        <OrganizationSettings
          organizationId={organization.id}
          organizationSlug={organization.slug}
        />
      </TabsContent>
      <TabsContent value="people" tabIndex={-1}>
        <OrganizationPeople organizationId={organization.id} />
      </TabsContent>
      <TabsContent value="roles" tabIndex={-1}>
        <OrganizationRoles />
      </TabsContent>
    </Tabs>
  )
}
