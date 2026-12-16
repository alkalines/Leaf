import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useSession,
  useUpdateMe,
} from "@/features/sessions/hooks"
import { ChangeAvatar } from "./change-avatar"

export type UserProfileProps = {
  className?: string
}

/// Profile card: display name and avatar of the signed-in account.
export function UserProfile({ className }: UserProfileProps) {
  const session = useSession()
  const update = useUpdateMe()
  const account = session.data
  const [displayName, setDisplayName] = useState("")
  const [language, setLanguage] = useState("")
  const [timezone, setTimezone] = useState("")

  useEffect(() => {
    if (!account) return
    setDisplayName(account.display_name ?? "")
    setLanguage(account.language ?? "")
    setTimezone(account.timezone ?? "")
  }, [account])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await update.mutateAsync({
        displayName: displayName.trim() || null,
        language: language.trim() || null,
        timezone: timezone.trim() || null,
      })
      toast.success("Profile updated.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">Profile</h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
          <CardContent className="flex flex-col gap-6">
            <ChangeAvatar />
            <Field>
              <FieldLabel htmlFor="profile-display-name">
                Display name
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
                <FieldLabel htmlFor="profile-email">Email</FieldLabel>
                <Input id="profile-email" value={account.email} disabled />
              </Field>
            )}
            <Field>
              <FieldLabel htmlFor="profile-language">Language</FieldLabel>
              <Input
                id="profile-language"
                autoComplete="language"
                placeholder="en-US"
                value={language}
                disabled={!account || update.isPending}
                onChange={(event) => setLanguage(event.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="profile-timezone">Timezone</FieldLabel>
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
              Save changes
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
