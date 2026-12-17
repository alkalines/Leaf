import { createFileRoute, Link, useNavigate } from "@tanstack/react-router"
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
import { errorMessage, useLogin, useRegister } from "@/features/sessions/hooks"

export const Route = createFileRoute("/register")({
  component: RegisterScreen,
})

function RegisterScreen() {
  const navigate = useNavigate()
  const register = useRegister()
  const signIn = useLogin()
  const [email, setEmail] = useState("")
  const [password, setPassword] = useState("")

  const submit = (event: { preventDefault: () => void }) => {
    event.preventDefault()

    // Registering signs the account in straight away, so the user lands on the
    // dashboard instead of a login form they just filled.
    register.mutate(
      { email, password },
      {
        onSuccess: () => {
          signIn.mutate(
            { email, password },
            {
              onSuccess: (result) => {
                if (result.status === "authenticated") {
                  void navigate({ to: "/" })
                } else {
                  void navigate({ to: "/login" })
                }
              },
            },
          )
        },
      },
    )
  }

  const failure = register.error ?? signIn.error
  const pending = register.isPending || signIn.isPending

  return (
    <main className="flex min-h-screen items-center justify-center p-6">
      <Card className="w-full max-w-sm">
        <CardHeader>
          <CardTitle>Create an account</CardTitle>
          <CardDescription>
            The first account of a fresh panel administers it.
          </CardDescription>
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
                autoComplete="new-password"
                required
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            </div>

            {failure ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(failure)}
              </p>
            ) : null}

            <Button type="submit" disabled={pending}>
              {pending ? "Creating" : "Create account"}
            </Button>
          </form>

          <p className="mt-4 text-sm text-muted-foreground">
            Already registered?{" "}
            <Link to="/login" className="underline underline-offset-4">
              Sign in
            </Link>
          </p>
        </CardContent>
      </Card>
    </main>
  )
}
