import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { ScrollText, ShieldCheck, User2 } from "lucide-react"
import { useEffect, useMemo } from "react"
import { Skeleton } from "@/components/ui/skeleton"
import { useOrganizations } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { OrganizationAudit } from "./organization-audit"
import { OrganizationPeople } from "./organization-people"
import { OrganizationRoles } from "./organization-roles"
import { OrganizationSettings } from "./organization-settings"

export type OrganizationView = "settings" | "people" | "roles" | "audit"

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
  audit: "audit",
}

const navItems = [
  { view: "settings", labelKey: "auth.organization.settings" },
  { view: "people", labelKey: "auth.organization.people", icon: User2 },
  { view: "roles", labelKey: "auth.organization.roles", icon: ShieldCheck },
  { view: "audit", labelKey: "auth.organization.audit", icon: ScrollText },
] as const

const navClass =
  "flex items-center gap-2 rounded-md px-2.5 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// Organization management shell with settings, people, roles, and audit log links.
export function Organization({
  className,
  hideNav,
  path,
  view,
  organizationSlug,
}: OrganizationProps) {
  const { t } = useTranslation()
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
      `[Leaf] Unknown organization path "${path}". Valid paths are: settings, people, roles, audit`,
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

  return (
    <div
      className={cn(
        "flex w-full flex-col gap-6 md:flex-row md:gap-8",
        className,
      )}
    >
      {!hideNav ? (
        <nav
          aria-label={t("auth.organization.label")}
          className="flex shrink-0 flex-col gap-1 md:w-40"
        >
          {navItems.map((item) => {
            const Icon = "icon" in item ? item.icon : null
            return (
              <Link
                key={item.view}
                to="/organization/$slug/$view"
                params={{ slug: organization.slug, view: item.view }}
                className={navClass}
              >
                {Icon ? <Icon className="size-4" /> : null}
                {t(item.labelKey)}
              </Link>
            )
          })}
        </nav>
      ) : null}

      <div className="min-w-0 flex-1">
        {currentView === "settings" ? (
          <OrganizationSettings
            organizationId={organization.id}
            organizationSlug={organization.slug}
          />
        ) : null}
        {currentView === "people" ? (
          <OrganizationPeople organizationId={organization.id} />
        ) : null}
        {currentView === "roles" ? <OrganizationRoles /> : null}
        {currentView === "audit" ? (
          <OrganizationAudit organizationId={organization.id} />
        ) : null}
      </div>
    </div>
  )
}
