import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import {
  errorMessage,
  useSession,
  useUpdateMe,
} from "@/features/sessions/hooks"
import { useLanguage } from "@/lib/i18n"
import { ChangeAvatar } from "./change-avatar"

export type UserProfileProps = {
  className?: string
}

/// Profile card: display name and avatar of the signed-in account.
export function UserProfile({ className }: UserProfileProps) {
  const session = useSession()
  const update = useUpdateMe()
  const { t, locale, languages, setLanguage } = useLanguage()
  const account = session.data
  const [displayName, setDisplayName] = useState("")
  const [timezone, setTimezone] = useState("")

  useEffect(() => {
    if (!account) return
    setDisplayName(account.display_name ?? "")
    setTimezone(account.timezone ?? "")
  }, [account])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await update.mutateAsync({
        displayName: displayName.trim() || null,
        timezone: timezone.trim() || null,
      })
      toast.success(t("settings.profile.updated"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("settings.profile.title")}
      </h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
          <CardContent className="flex flex-col gap-6">
            <ChangeAvatar />
            <Field>
              <FieldLabel htmlFor="profile-display-name">
                {t("settings.profile.displayName")}
              </FieldLabel>
              <Input
                id="profile-display-name"
                name="display_name"
                autoComplete="name"
                value={displayName}
                disabled={!account || update.isPending}
                onChange={(event) => setDisplayName(event.target.value)}
              />
            </Field>
            {account?.email && (
              <Field>
                <FieldLabel htmlFor="profile-email">
                  {t("settings.profile.email")}
                </FieldLabel>
                <Input id="profile-email" value={account.email} disabled />
              </Field>
            )}
            <Field>
              <FieldLabel htmlFor="profile-language">
                {t("settings.profile.language")}
              </FieldLabel>
              <Select
                value={locale}
                onValueChange={(value) => void setLanguage(value)}
                disabled={!account || update.isPending}
              >
                <SelectTrigger id="profile-language" className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {languages.map((language) => (
                    <SelectItem key={language.code} value={language.code}>
                      {language.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel htmlFor="profile-timezone">
                {t("settings.profile.timezone")}
              </FieldLabel>
              <Input
                id="profile-timezone"
                autoComplete="off"
                placeholder="America/Sao_Paulo"
                value={timezone}
                disabled={!account || update.isPending}
                onChange={(event) => setTimezone(event.target.value)}
              />
            </Field>
          </CardContent>
          <CardFooter>
            <Button
              type="submit"
              size="sm"
              disabled={!account || update.isPending}
            >
              {t("settings.profile.save")}
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
