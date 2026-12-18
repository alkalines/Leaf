import { useQuery } from "@tanstack/react-query"
import { ShieldCheck } from "lucide-react"
import { useState } from "react"
import { listRoles } from "@/client"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent } from "@/components/ui/card"
import {
  Item,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

export type OrganizationRolesProps = {
  className?: string
}

/// The role catalog the panel applies across organizations.
export function OrganizationRoles({ className }: OrganizationRolesProps) {
  const { t } = useTranslation()
  const [pending] = useState(false)
  const roles = useQuery({
    queryKey: ["roles"],
    queryFn: async () => {
      try {
        const { data } = await listRoles({ throwOnError: true })
        return data.data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const list = roles.data ?? []

  return (
    <div className={className}>
      <h2 className="mb-3 text-sm font-semibold">
        {t("auth.organization.roles")}
      </h2>
      <Card className="p-0">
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
            <p className="p-4 text-sm text-muted-foreground">
              {t("auth.organization.noRoles")}
            </p>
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
                        <Badge variant="secondary">
                          {t("auth.organization.builtIn")}
                        </Badge>
                      )}
                    </ItemTitle>
                    <ItemDescription>
                      {t("auth.organization.permissions", {
                        count: role.permissions.length,
                      })}
                    </ItemDescription>
                  </ItemContent>
                </Item>
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
