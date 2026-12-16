import { useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { errorMessage } from "@/features/sessions/hooks"
import {
  useOrganizations,
  useUpdateOrganization,
} from "@/features/settings/hooks"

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
    <div>
      <h2 className="mb-3 text-sm font-semibold">Organization profile</h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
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
          <CardFooter>
            <Button
              type="submit"
              size="sm"
              disabled={!organization || update.isPending}
            >
              Save changes
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
