import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  errorMessage,
  useChangeEmail,
  useSession,
} from "@/features/sessions/hooks"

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
    <div>
      <h2 className="mb-3 text-sm font-semibold">Change email</h2>
      <Card className={cn(className)}>
        <form onSubmit={submit}>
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
          <CardFooter>
            <Button
              type="submit"
              size="sm"
              disabled={!session.data || change.isPending}
            >
              Update email
            </Button>
          </CardFooter>
        </form>
      </Card>
    </div>
  )
}
