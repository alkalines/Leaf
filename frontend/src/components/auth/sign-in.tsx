import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { ArrowLeft, Building2 } from "lucide-react"
import { useState } from "react"
import { discoverSso, listSignInProviders, startSsoSignIn } from "@/client"
import { ErrorAlert, ErrorText } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
  FieldSeparator,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { isChallengeView, useLogin } from "@/features/sessions/hooks"
import { errorMessage } from "@/lib/api"
import { PasswordInput } from "./password-input"
import { storeChallengeToken } from "./two-factor/challenge-storage"

export type SignInProps = {
  className?: string
  redirectTo?: string
}

/// Render the panel sign-in form. The standard email-or-username and password
/// form is always available; the explicit "Sign in with SSO" action opens
/// organization SSO discovery for an email address.
export function SignIn({ className, redirectTo }: SignInProps) {
  const navigate = useNavigate()
  const login = useLogin()
  const providers = useQuery({
    queryKey: ["sso", "sign-in-providers"],
    queryFn: async () => {
      const { data } = await listSignInProviders({ throwOnError: true })

      return data?.data ?? []
    },
    retry: false,
  })
  const [mode, setMode] = useState<"password" | "sso">("password")
  const [identifier, setIdentifier] = useState("")
  const [password, setPassword] = useState("")
  const [ssoEmail, setSsoEmail] = useState("")
  const [discovering, setDiscovering] = useState(false)
  const [ssoError, setSsoError] = useState<string | undefined>(undefined)

  const target = redirectTo ?? "/"

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSsoError(undefined)

    login.mutate(
      {
        identifier: identifier.trim(),
        password,
      },
      {
        onSuccess: (data) => {
          if (isChallengeView(data)) {
            storeChallengeToken(data.token)
            void navigate({
              to: "/auth/two-factor",
              search: { redirectTo: target },
            })
            return
          }

          void navigate({ to: target })
        },
      },
    )
  }

  const discover = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSsoError(undefined)

    const email = ssoEmail.trim()
    if (email === "") {
      return
    }

    void (async () => {
      setDiscovering(true)
      try {
        const { data } = await discoverSso({
          body: { email },
          throwOnError: true,
        })
        if (data.authorize_url) {
          window.location.assign(data.authorize_url)
          return
        }
        setSsoError("No SSO provider is configured for this email.")
      } catch (error) {
        setSsoError(errorMessage(error))
      } finally {
        setDiscovering(false)
      }
    })()
  }

  const signInWithProvider = (providerId: string) => {
    setSsoError(undefined)

    void (async () => {
      try {
        const { data } = await startSsoSignIn({
          body: { provider_id: providerId },
          throwOnError: true,
        })

        window.location.assign(data.authorize_url)
      } catch (error) {
        setSsoError(errorMessage(error))
      }
    })()
  }

  const openSso = () => {
    setSsoError(undefined)
    if (identifier.includes("@")) {
      setSsoEmail(identifier.trim())
    }
    setMode("sso")
  }

  const availableProviders = providers.data ?? []
  const pending = login.isPending || discovering

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Sign in</h1>
      </CardHeader>

      <CardContent>
        <div className="flex flex-col gap-6">
          {mode === "password" ? (
            <div
              key="password"
              className="flex flex-col gap-6 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
            >
              <form onSubmit={submit} noValidate>
                <FieldGroup>
                  <Field>
                    <FieldLabel htmlFor="identifier">
                      Email or username
                    </FieldLabel>
                    <Input
                      id="identifier"
                      name="identifier"
                      type="text"
                      autoComplete="username"
                      placeholder="you@example.com"
                      required
                      disabled={login.isPending}
                      value={identifier}
                      onChange={(event) => setIdentifier(event.target.value)}
                    />
                  </Field>

                  <Field>
                    <FieldLabel htmlFor="password">Password</FieldLabel>
                    <PasswordInput
                      id="password"
                      name="password"
                      autoComplete="current-password"
                      required
                      disabled={login.isPending}
                      value={password}
                      onChange={(event) => setPassword(event.target.value)}
                    />
                  </Field>

                  {login.isError ? <ErrorAlert error={login.error} /> : null}

                  {ssoError ? <ErrorText>{ssoError}</ErrorText> : null}

                  <Button type="submit" disabled={login.isPending}>
                    Sign in
                  </Button>
                </FieldGroup>
              </form>

              <FieldSeparator>OR</FieldSeparator>

              <div className="flex flex-col gap-3">
                <Button
                  type="button"
                  variant="outline"
                  disabled={pending}
                  onClick={openSso}
                >
                  <Building2 />
                  Sign in with SSO
                </Button>

                {availableProviders.map((provider) => (
                  <Button
                    key={provider.provider_id}
                    type="button"
                    variant="outline"
                    onClick={() => signInWithProvider(provider.provider_id)}
                  >
                    Continue with {provider.provider_id}
                  </Button>
                ))}
              </div>
            </div>
          ) : (
            <div
              key="sso"
              className="flex flex-col gap-4 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
            >
              <Button
                type="button"
                variant="outline"
                className="w-full justify-center text-muted-foreground"
                disabled={discovering}
                onClick={() => {
                  setMode("password")
                  setSsoError(undefined)
                }}
              >
                <ArrowLeft />
                Back to sign in
              </Button>

              <form onSubmit={discover} noValidate>
                <FieldGroup>
                  <Field>
                    <FieldLabel htmlFor="sso-email">Email</FieldLabel>
                    <Input
                      id="sso-email"
                      name="email"
                      type="email"
                      autoComplete="email"
                      placeholder="you@example.com"
                      required
                      disabled={discovering}
                      value={ssoEmail}
                      onChange={(event) => setSsoEmail(event.target.value)}
                    />
                  </Field>

                  {ssoError ? <ErrorText>{ssoError}</ErrorText> : null}

                  <Button type="submit" disabled={discovering}>
                    {discovering ? "Checking sign-in…" : "Continue"}
                  </Button>
                </FieldGroup>
              </form>
            </div>
          )}
        </div>

        <div className="mt-4 flex flex-col items-center gap-3">
          <Link
            to="/auth/forgot-password"
            className="self-center text-sm underline-offset-4 hover:underline"
          >
            Forgot password?
          </Link>

          <FieldDescription className="text-center">
            Need to create an account?{" "}
            <Link to="/auth/sign-up" className="underline underline-offset-4">
              Sign up
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
