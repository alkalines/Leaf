import { cn } from "cn"
import { Trash2, Upload } from "lucide-react"
import { type ChangeEvent, useRef, useState } from "react"
import { toast } from "sonner"
import { UserAvatar } from "@/components/auth/user/user-avatar"
import { Button } from "@/components/ui/button"
import { Field, FieldLabel } from "@/components/ui/field"
import { errorMessage, useUpdateMe } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export type ChangeAvatarProps = {
  className?: string
}

const MAX_AVATAR_BYTES = 1024 * 1024

function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(new Error("could not read the image"))
    reader.readAsDataURL(file)
  })
}

/// Upload or clear the current account's avatar.
export function ChangeAvatar({ className }: ChangeAvatarProps) {
  const { t } = useTranslation()
  const update = useUpdateMe()
  const inputRef = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState(false)

  async function handleFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0]
    event.target.value = ""
    if (!file) return

    if (file.size > MAX_AVATAR_BYTES) {
      toast.error(t("auth.avatar.tooLarge"))
      return
    }

    setBusy(true)
    try {
      const dataUrl = await readFileAsDataUrl(file)
      await update.mutateAsync({ avatar: dataUrl })
      toast.success(t("auth.avatar.updated"))
    } catch (error) {
      toast.error(error instanceof Error ? error.message : errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  async function handleClear() {
    setBusy(true)
    try {
      await update.mutateAsync({ avatar: null })
      toast.success(t("auth.avatar.removed"))
    } catch (error) {
      toast.error(error instanceof Error ? error.message : errorMessage(error))
    } finally {
      setBusy(false)
    }
  }

  return (
    <Field className={cn(className)}>
      <FieldLabel>{t("auth.avatar.title")}</FieldLabel>
      <div className="flex items-center gap-3">
        <UserAvatar className="size-14" />
        <div className="flex flex-wrap gap-2">
          <input
            ref={inputRef}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            className="sr-only"
            onChange={(event) => void handleFile(event)}
          />
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={busy}
            onClick={() => inputRef.current?.click()}
          >
            <Upload className="size-4" />
            {t("auth.avatar.upload")}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => void handleClear()}
          >
            <Trash2 className="size-4" />
            {t("common.remove")}
          </Button>
        </div>
      </div>
    </Field>
  )
}
