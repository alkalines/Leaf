import { useNavigate } from "@tanstack/react-router"
import { Fragment, useState } from "react"

import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Item, ItemGroup, ItemSeparator } from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { useOrganizations } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { CreateOrganizationDialog } from "./create-organization-dialog"
import { OrganizationRow } from "./organization-row"

export type OrganizationsProps = {
  className?: string
}

/// Lists the caller's organizations with a create dialog and Manage actions.
export function Organizations({ className }: OrganizationsProps) {
  const { t } = useTranslation()
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const [createOpen, setCreateOpen] = useState(false)
  const list = organizations.data ?? []

  async function manage(organization: { id: string; slug: string }) {
    await navigate({
      to: "/organization/$slug/$view",
      params: { slug: organization.slug, view: "settings" },
    })
  }

  return (
    <>
      <div className={className}>
        <div className="flex flex-col gap-3">
          <div className="flex items-end justify-between gap-3">
            <h2 className="truncate text-sm font-semibold">
              {t("auth.organization.organizations")}
            </h2>
            <Button
              className="shrink-0"
              size="sm"
              onClick={() => setCreateOpen(true)}
            >
              {t("auth.organization.create")}
            </Button>
          </div>

          <Card className="p-0">
            <CardContent className="p-0">
              {organizations.isPending ? (
                <ItemGroup>
                  <Item>
                    <Skeleton className="h-10 w-full" />
                  </Item>
                </ItemGroup>
              ) : list.length === 0 ? (
                <div className="flex flex-col items-center gap-2 p-8 text-center text-sm text-muted-foreground">
                  <p>{t("auth.organization.none")}</p>
                  <Button size="sm" onClick={() => setCreateOpen(true)}>
                    {t("auth.organization.create")}
                  </Button>
                </div>
              ) : (
                <ItemGroup className="gap-0">
                  {list.map((organization, index) => (
                    <Fragment key={organization.id}>
                      {index > 0 && <ItemSeparator />}
                      <OrganizationRow
                        organization={organization}
                        onManage={() => void manage(organization)}
                      />
                    </Fragment>
                  ))}
                </ItemGroup>
              )}
            </CardContent>
          </Card>
        </div>
      </div>

      <CreateOrganizationDialog
        open={createOpen}
        onOpenChange={setCreateOpen}
        onCreated={(organization) => void manage(organization)}
      />
    </>
  )
}
