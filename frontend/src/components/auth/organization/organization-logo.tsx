import { cn } from "cn"
import { Briefcase } from "lucide-react"
import type { ComponentProps, ReactNode } from "react"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Skeleton } from "@/components/ui/skeleton"

export type OrganizationLogoSize = "sm" | "md" | "lg"

export type OrganizationLogoOrganization = {
  name?: string | null
  logo?: string | null
}

export type OrganizationLogoProps = {
  className?: string
  fallback?: ReactNode
  isPending?: boolean
  organization?: OrganizationLogoOrganization | null
  size?: OrganizationLogoSize
}

const sizeClasses: Record<OrganizationLogoSize, string> = {
  sm: "size-8",
  md: "size-10",
  lg: "size-12",
}

/// Organization avatar with initials fallback.
export function OrganizationLogo({
  className,
  fallback,
  isPending,
  organization,
  size = "sm",
  ...props
}: OrganizationLogoProps &
  Omit<ComponentProps<typeof Avatar>, "children" | "size">) {
  if (isPending && !organization) {
    return (
      <Skeleton className={cn("rounded-full", sizeClasses[size], className)} />
    )
  }

  const initials = organization?.name?.slice(0, 2).toUpperCase()
  const logo = organization?.logo?.trim() || undefined

  return (
    <Avatar
      className={cn("rounded-full", sizeClasses[size], className)}
      {...props}
    >
      <AvatarImage alt={organization?.name ?? "Organization"} src={logo} />
      <AvatarFallback className="text-muted-foreground!">
        {fallback || initials || <Briefcase className="size-4" />}
      </AvatarFallback>
    </Avatar>
  )
}
