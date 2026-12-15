import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  errorMessage,
  useBeginTwoFactor,
  useChangePassword,
  useConfirmTwoFactor,
  useDisableTwoFactor,
  useSession,
} from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/account")({
  component: AccountScreen,
})

function AccountScreen() {
  const session = useSession()
  const changePassword = useChangePassword()
  const beginTwoFactor = useBeginTwoFactor()
  const confirmTwoFactor = useConfirmTwoFactor()
  const disableTwoFactor = useDisableTwoFactor()

  const [currentPassword, setCurrentPassword] = useState("")
  const [newPassword, setNewPassword] = useState("")
  const [code, setCode] = useState("")

  const account = session.data
  const active = account?.two_factor_active ?? false

  return (
    <div className="flex max-w-xl flex-col gap-4">
      <h1 className="text-xl font-semibold">Account</h1>

      <Card>
        <CardHeader>
          <CardTitle>Password</CardTitle>
          <CardDescription>{account?.email}</CardDescription>
        </CardHeader>
        <CardContent>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              changePassword.mutate(
                { currentPassword, newPassword },
                {
                  onSuccess: () => {
                    setCurrentPassword("")
                    setNewPassword("")
                  },
                },
              )
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="current">Current password</Label>
              <Input
                id="current"
                type="password"
                autoComplete="current-password"
                required
                value={currentPassword}
                onChange={(event) => setCurrentPassword(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="next">New password</Label>
              <Input
                id="next"
                type="password"
                autoComplete="new-password"
                required
                value={newPassword}
                onChange={(event) => setNewPassword(event.target.value)}
              />
            </div>

            {changePassword.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(changePassword.error)}
              </p>
            ) : null}
            {changePassword.isSuccess ? (
              <p role="status" className="text-sm text-emerald-600">
                Password changed.
              </p>
            ) : null}

            <Button type="submit" disabled={changePassword.isPending}>
              Change password
            </Button>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Two-factor authentication</CardTitle>
          <CardDescription>
            {active
              ? "Active. Enter a code to turn it off."
              : "Add a second factor from an authenticator app."}
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          {!active && beginTwoFactor.data === undefined ? (
            <Button
              disabled={beginTwoFactor.isPending}
              onClick={() => beginTwoFactor.mutate()}
            >
              Start activation
            </Button>
          ) : null}

          {beginTwoFactor.data ? (
            <>
              <p className="text-sm">
                Add this secret to your authenticator:{" "}
                <code className="rounded bg-muted px-1.5 py-0.5 text-xs">
                  {beginTwoFactor.data.secret}
                </code>
              </p>
              <p className="text-xs break-all text-muted-foreground">
                {beginTwoFactor.data.otpauth_uri}
              </p>
            </>
          ) : null}

          {!active && beginTwoFactor.data !== undefined ? (
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                confirmTwoFactor.mutate(code, {
                  onSuccess: () => setCode(""),
                })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="confirm-code">Code from the app</Label>
                <Input
                  id="confirm-code"
                  inputMode="numeric"
                  required
                  value={code}
                  onChange={(event) => setCode(event.target.value)}
                />
              </div>
              {confirmTwoFactor.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(confirmTwoFactor.error)}
                </p>
              ) : null}
              <Button type="submit" disabled={confirmTwoFactor.isPending}>
                Confirm activation
              </Button>
            </form>
          ) : null}

          {active ? (
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                disableTwoFactor.mutate(code, {
                  onSuccess: () => setCode(""),
                })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="disable-code">Code from the app</Label>
                <Input
                  id="disable-code"
                  inputMode="numeric"
                  required
                  value={code}
                  onChange={(event) => setCode(event.target.value)}
                />
              </div>
              {disableTwoFactor.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(disableTwoFactor.error)}
                </p>
              ) : null}
              <Button
                type="submit"
                variant="destructive"
                disabled={disableTwoFactor.isPending}
              >
                Turn off
              </Button>
            </form>
          ) : null}
        </CardContent>
      </Card>
    </div>
  )
}
