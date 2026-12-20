import { useEffect, useState } from "react"
import { toast } from "sonner"
import { SettingsCard } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { CardContent } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { useChangeEmail, useSession } from "@/features/sessions/hooks"
import { errorMessage } from "@/lib/api"

export type ChangeEmailProps = {
  className?: string
}

/// Change the account email; the panel requires the current password.
export function ChangeEmail({ className }: ChangeEmailProps) {
  const session = useSession()
  const change = useChangeEmail()
  const [email, setEmail] = useState("")
  const [currentPassword, setCurrentPassword] = useState("")

  useEffect(() => {
    if (session.data) setEmail(session.data.email)
  }, [session.data])

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await change.mutateAsync({ newEmail: email.trim(), currentPassword })
      setCurrentPassword("")
      toast.success("Email updated.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <SettingsCard
      title="Change email"
      className={className}
      onSubmit={submit}
      footer={
        <Button
          type="submit"
          size="sm"
          disabled={!session.data || change.isPending}
        >
          Update email
        </Button>
      }
    >
      <CardContent className="flex flex-col gap-4">
        <Field>
          <FieldLabel htmlFor="change-email-address">Email</FieldLabel>
          <Input
            id="change-email-address"
            type="email"
            autoComplete="email"
            value={email}
            disabled={!session.data || change.isPending}
            onChange={(event) => setEmail(event.target.value)}
            required
          />
        </Field>
        <Field>
          <FieldLabel htmlFor="change-email-password">
            Current password
          </FieldLabel>
          <Input
            id="change-email-password"
            type="password"
            autoComplete="current-password"
            value={currentPassword}
            disabled={!session.data || change.isPending}
            onChange={(event) => setCurrentPassword(event.target.value)}
            required
          />
        </Field>
      </CardContent>
    </SettingsCard>
  )
}
