import { createFileRoute, Link, useNavigate } from "@tanstack/react-router"
import { useState } from "react"
import { requestPasswordReset, resetPassword } from "@/client"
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
import { errorMessage, useLogin } from "@/features/sessions/hooks"

export const Route = createFileRoute("/login")({
  component: LoginScreen,
})

function LoginScreen() {
  const navigate = useNavigate()
  const signIn = useLogin()
  const [email, setEmail] = useState("")
  const [password, setPassword] = useState("")
  const [totpCode, setTotpCode] = useState("")
  const [emailCode, setEmailCode] = useState("")
  const [needsEmailCode, setNeedsEmailCode] = useState(false)
  const [resetting, setResetting] = useState(false)
  const [resetCode, setResetCode] = useState("")
  const [newPassword, setNewPassword] = useState("")
  const [resetSent, setResetSent] = useState(false)
  const [resetError, setResetError] = useState("")
  const [resetDone, setResetDone] = useState(false)

  const sendResetCode = async () => {
    setResetError("")
    try {
      await requestPasswordReset({ body: { email }, throwOnError: true })
      setResetSent(true)
    } catch (error) {
      setResetError(errorMessage(error))
    }
  }

  const completeReset = async () => {
    setResetError("")
    try {
      await resetPassword({
        body: { email, code: resetCode, new_password: newPassword },
        throwOnError: true,
      })
      setResetDone(true)
      setResetting(false)
    } catch (error) {
      setResetError(errorMessage(error))
    }
  }
  const submit = (event: { preventDefault: () => void }) => {
    event.preventDefault()

    signIn.mutate(
      {
        email,
        password,
        totpCode: totpCode === "" ? undefined : totpCode,
        emailCode: emailCode === "" ? undefined : emailCode,
      },
      {
        onSuccess: (result) => {
          if (result.status === "email_code_required") {
            setNeedsEmailCode(true)
            return
          }
          void navigate({ to: "/" })
        },
      },
    )
  }

  return (
    <main className="flex min-h-screen items-center justify-center p-6">
      <Card className="w-full max-w-sm">
        <CardHeader>
          <CardTitle>Sign in</CardTitle>
          <CardDescription>Use the account you registered.</CardDescription>
        </CardHeader>
        <CardContent>
          <form className="flex flex-col gap-3" onSubmit={submit}>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="email">Email</Label>
              <Input
                id="email"
                name="email"
                type="email"
                autoComplete="email"
                required
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="password">Password</Label>
              <Input
                id="password"
                name="password"
                type="password"
                autoComplete="current-password"
                required
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="totp">Authenticator code</Label>
              <Input
                id="totp"
                name="totp"
                inputMode="numeric"
                autoComplete="one-time-code"
                placeholder="Only when 2FA is on"
                value={totpCode}
                onChange={(event) => setTotpCode(event.target.value)}
              />
            </div>
            {needsEmailCode ? (
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="email-code">Email code</Label>
                <Input
                  id="email-code"
                  name="email-code"
                  inputMode="numeric"
                  autoComplete="one-time-code"
                  placeholder="Code sent to your email"
                  value={emailCode}
                  onChange={(event) => setEmailCode(event.target.value)}
                />
              </div>
            ) : null}

            {signIn.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(signIn.error)}
              </p>
            ) : null}

            <Button type="submit" disabled={signIn.isPending}>
              {signIn.isPending ? "Signing in" : "Sign in"}
            </Button>
          </form>

          {resetting ? (
            <form
              className="mt-4 flex flex-col gap-3 border-t pt-4"
              onSubmit={(event) => {
                event.preventDefault()
                void completeReset()
              }}
            >
              <p className="text-sm text-muted-foreground">
                {resetSent
                  ? "Enter the code sent to your email."
                  : "Request a reset code by email."}
              </p>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="reset-code">Reset code</Label>
                <Input
                  id="reset-code"
                  inputMode="numeric"
                  required
                  value={resetCode}
                  onChange={(event) => setResetCode(event.target.value)}
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="reset-password">New password</Label>
                <Input
                  id="reset-password"
                  type="password"
                  autoComplete="new-password"
                  required
                  value={newPassword}
                  onChange={(event) => setNewPassword(event.target.value)}
                />
              </div>
              {resetError !== "" ? (
                <p role="alert" className="text-sm text-destructive">
                  {resetError}
                </p>
              ) : null}
              <div className="flex gap-2">
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => void sendResetCode()}
                >
                  Send code
                </Button>
                <Button type="submit">Reset password</Button>
              </div>
            </form>
          ) : null}
          {resetDone ? (
            <p role="status" className="mt-3 text-sm text-emerald-600">
              Password reset.
            </p>
          ) : null}
          <p className="mt-4 text-sm text-muted-foreground">
            <button
              type="button"
              className="underline underline-offset-4"
              onClick={() => setResetting((open) => !open)}
            >
              Forgot password?
            </button>
          </p>
          <p className="mt-2 text-sm text-muted-foreground">
            No account yet?{" "}
            <Link to="/register" className="underline underline-offset-4">
              Register
            </Link>
          </p>
        </CardContent>
      </Card>
    </main>
  )
}
