import { Settings as SettingsIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import { Item, ItemActions } from "@/components/ui/item"
import { useTranslation } from "@/lib/i18n"
import { OrganizationView } from "./organization-view"

export type OrganizationRowProps = {
  organization: { id: string; name: string; slug: string; logo?: string | null }
  onManage: () => void
  role?: string | null
}

/// Single organization row with a Manage action.
export function OrganizationRow({
  organization,
  onManage,
  role,
}: OrganizationRowProps) {
  const { t } = useTranslation()
  return (
    <Item>
      <OrganizationView
        className="flex-1"
        organization={{ ...organization, role }}
      />
      <ItemActions>
        <Button
          variant="outline"
          size="sm"
          onClick={onManage}
          aria-label={t("auth.organization.manageName", {
            name: organization.name,
          })}
        >
          <SettingsIcon />
          {t("auth.organization.manage")}
        </Button>
      </ItemActions>
    </Item>
  )
}
