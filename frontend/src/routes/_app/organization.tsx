import { createFileRoute, Outlet } from "@tanstack/react-router"
import { PageHeader } from "@/components/interface/primitives"
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/organization")({
  component: OrganizationLayout,
})

function OrganizationLayout() {
  const { t } = useTranslation()
  return (
    <div className="flex w-full max-w-4xl flex-col gap-6">
      <PageHeader
        title={t("organization.layout.title")}
        description={t("organization.layout.description")}
      />
      <Outlet />
    </div>
  )
}
