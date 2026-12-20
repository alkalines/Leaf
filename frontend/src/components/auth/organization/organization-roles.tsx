import { cn } from "cn"
import { ShieldCheck } from "lucide-react"
import { useState } from "react"
import { listRoles } from "@/client"
import { SettingsCard } from "@/components/interface/primitives"
import { Badge } from "@/components/ui/badge"
import { CardContent } from "@/components/ui/card"
import {
  Item,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { useQueryData } from "@/features/admin/kit"

export type OrganizationRolesProps = {
  className?: string
}

/// The role catalog the panel applies across organizations.
export function OrganizationRoles({ className }: OrganizationRolesProps) {
  const [pending] = useState(false)
  const roles = useQueryData(["roles"], async () => {
    const { data } = await listRoles({ throwOnError: true })
    return data.data
  })

  const list = roles.data ?? []

  return (
    <SettingsCard title="Roles" className={cn("p-0", className)}>
      <CardContent className="p-0">
        {roles.isPending || pending ? (
          <div className="p-4">
            <Skeleton className="h-10 w-full" />
          </div>
        ) : roles.isError ? (
          <p role="alert" className="p-4 text-sm text-destructive">
            {roles.error.message}
          </p>
        ) : list.length === 0 ? (
          <p className="p-4 text-sm text-muted-foreground">No roles.</p>
        ) : (
          <div className="divide-y">
            {list.map((role) => (
              <Item key={role.id} className="border-0">
                <ItemMedia variant="icon">
                  <ShieldCheck />
                </ItemMedia>
                <ItemContent>
                  <ItemTitle>
                    {role.name}
                    {role.built_in && (
                      <Badge variant="secondary">Built-in</Badge>
                    )}
                  </ItemTitle>
                  <ItemDescription>
                    {role.permissions.length} permissions
                  </ItemDescription>
                </ItemContent>
              </Item>
            ))}
          </div>
        )}
      </CardContent>
    </SettingsCard>
  )
}
