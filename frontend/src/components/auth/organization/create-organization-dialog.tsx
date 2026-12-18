import { Briefcase } from "lucide-react"
import { useEffect, useState } from "react"
import { toast } from "sonner"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { errorMessage } from "@/features/sessions/hooks"
import { useCreateOrganization } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { sanitizeSlug } from "./sanitize-slug"

export type CreateOrganizationDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  hideSlug?: boolean
  onCreated?: (organization: { id: string; name: string; slug: string }) => void
}

/// Dialog for creating an organization; the creator becomes its owner.
export function CreateOrganizationDialog({
  open,
  onOpenChange,
  hideSlug = false,
  onCreated,
}: CreateOrganizationDialogProps) {
  const { t } = useTranslation()
  const create = useCreateOrganization()
  const [name, setName] = useState("")
  const [slug, setSlug] = useState("")
  const [slugEdited, setSlugEdited] = useState(false)

  useEffect(() => {
    if (!open) {
      setName("")
      setSlug("")
      setSlugEdited(false)
    }
  }, [open])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    const trimmed = name.trim()
    const resolvedSlug = (slugEdited ? slug : sanitizeSlug(trimmed)).trim()
    try {
      const organization = await create.mutateAsync({
        name: trimmed,
        slug: resolvedSlug,
      })
      toast.success(t("auth.organization.created"))
      onOpenChange(false)
      onCreated?.(organization)
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <Briefcase />
              {t("auth.organization.create")}
            </DialogTitle>
            <DialogDescription>
              {t("auth.organization.createDesc")}
            </DialogDescription>
          </DialogHeader>

          <Field>
            <FieldLabel htmlFor="create-organization-name">
              {t("common.name")}
            </FieldLabel>
            <Input
              id="create-organization-name"
              value={name}
              disabled={create.isPending}
              onChange={(event) => {
                const next = event.target.value
                setName(next)
                if (!slugEdited) setSlug(sanitizeSlug(next))
              }}
              required
            />
          </Field>

          {!hideSlug && (
            <Field>
              <FieldLabel htmlFor="create-organization-slug">
                {t("common.slug")}
              </FieldLabel>
              <Input
                id="create-organization-slug"
                value={slug}
                disabled={create.isPending}
                onChange={(event) => {
                  setSlug(sanitizeSlug(event.target.value))
                  setSlugEdited(true)
                }}
                required
              />
            </Field>
          )}

          <DialogFooter>
            <DialogClose asChild>
              <Button type="button" variant="outline">
                {t("common.cancel")}
              </Button>
            </DialogClose>
            <Button type="submit" disabled={create.isPending}>
              {t("auth.organization.create")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
