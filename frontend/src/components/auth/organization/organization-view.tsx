import { cn } from "cn"
import type { ComponentProps } from "react"
import { Badge } from "@/components/ui/badge"
import { Skeleton } from "@/components/ui/skeleton"
import {
  OrganizationLogo,
  type OrganizationLogoSize,
} from "./organization-logo"

export type OrganizationSummary = {
  id?: string
  name: string
  slug?: string | null
  logo?: string | null
  role?: string | null
}

export type OrganizationViewProps = {
  className?: string
  isPending?: boolean
  size?: OrganizationLogoSize
  hideRole?: boolean
  hideSlug?: boolean
  organization?: OrganizationSummary | null
}

/// Compact organization row: logo, name, optional role badge, optional slug.
export function OrganizationView({
  className,
  isPending,
  size = "md",
  hideSlug = false,
  hideRole = false,
  organization,
  ...props
}: OrganizationViewProps & ComponentProps<"div">) {
  if (isPending && !organization) {
    return (
      <div
        className={cn("flex min-w-0 items-center gap-2", className)}
        {...props}
      >
        <Skeleton className="size-8 rounded-full" />
        <div className="flex flex-col gap-1">
          <Skeleton className="h-4 w-24" />
          {!hideSlug && <Skeleton className="h-3 w-16" />}
        </div>
      </div>
    )
  }

  return (
    <div
      className={cn("flex min-w-0 items-center gap-2", className)}
      {...props}
    >
      <OrganizationLogo
        organization={organization}
        className={size === "sm" ? "size-5" : undefined}
        size={size === "lg" ? "md" : "sm"}
      />

      <div className="flex min-w-0 flex-col">
        <div className="flex min-w-0 items-center gap-2">
          <p className="truncate text-sm/tight font-medium text-foreground">
            {organization?.name}
          </p>
          {!hideRole && organization?.role && (
            <Badge variant="secondary" className="-my-0.5 shrink-0">
              {organization.role}
            </Badge>
          )}
        </div>
        {!hideSlug && organization?.slug && (
          <p className="truncate text-xs/tight font-mono text-muted-foreground">
            {organization.slug}
          </p>
        )}
      </div>
    </div>
  )
}
