import { useNavigate } from "@tanstack/react-router"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { SettingsCard } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { CardContent } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  useOrganizations,
  useUpdateOrganization,
} from "@/features/settings/hooks"
import { errorMessage } from "@/lib/api"

export type OrganizationProfileProps = {
  className?: string
  organizationId: string
  organizationSlug: string
}

/// Profile card for an organization: name and slug.
export function OrganizationProfile({
  className,
  organizationId,
}: OrganizationProfileProps) {
  const navigate = useNavigate()
  const organizations = useOrganizations()
  const update = useUpdateOrganization()
  const organization =
    organizations.data?.find((item) => item.id === organizationId) ?? null
  const [name, setName] = useState("")
  const [slug, setSlug] = useState("")

  useEffect(() => {
    if (!organization) return
    setName(organization.name)
    setSlug(organization.slug)
  }, [organization])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      const updated = await update.mutateAsync({
        id: organizationId,
        body: { name: name.trim(), slug: slug.trim() },
      })
      toast.success("Organization updated.")
      if (updated.slug !== organization?.slug) {
        await navigate({
          to: "/organization/$slug/$view",
          params: { slug: updated.slug, view: "settings" },
        })
      }
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <SettingsCard
      title="Organization profile"
      className={className}
      onSubmit={submit}
      footer={
        <Button
          type="submit"
          size="sm"
          disabled={!organization || update.isPending}
        >
          Save changes
        </Button>
      }
    >
      <CardContent className="flex flex-col gap-4">
        <Field>
          <FieldLabel htmlFor="organization-name">Name</FieldLabel>
          <Input
            id="organization-name"
            value={name}
            disabled={!organization || update.isPending}
            onChange={(event) => setName(event.target.value)}
            required
          />
        </Field>
        <Field>
          <FieldLabel htmlFor="organization-slug">Slug</FieldLabel>
          <Input
            id="organization-slug"
            value={slug}
            disabled={!organization || update.isPending}
            onChange={(event) => setSlug(event.target.value)}
            required
          />
        </Field>
      </CardContent>
    </SettingsCard>
  )
}
