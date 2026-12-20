import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useState } from "react"
import { discoverSso, listSignInProviders, startSsoSignIn } from "@/client"
import { ErrorAlert, ErrorText } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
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

/// Render the panel sign-in form for an email or username. An email is
/// discovered against organization SSO first and redirected when one matches;
/// otherwise the password and other sign-in methods appear.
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
  const [step, setStep] = useState<"identifier" | "password">("identifier")
  const [identifier, setIdentifier] = useState("")
  const [password, setPassword] = useState("")
  const [rememberMe, setRememberMe] = useState(false)
  const [discovering, setDiscovering] = useState(false)
  const [ssoError, setSsoError] = useState<string | undefined>(undefined)

  const target = redirectTo ?? "/"

  const continueWithIdentifier = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSsoError(undefined)

    const value = identifier.trim()
    if (value === "") {
      return
    }

    if (!value.includes("@")) {
      setStep("password")
      return
    }

    void (async () => {
      setDiscovering(true)
      try {
        const { data } = await discoverSso({
          body: { email: value },
          throwOnError: true,
        })
        if (data.authorize_url) {
          window.location.assign(data.authorize_url)
          return
        }
        setStep("password")
      } catch (error) {
        setSsoError(errorMessage(error))
      } finally {
        setDiscovering(false)
      }
    })()
  }

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSsoError(undefined)

    login.mutate(
      {
        identifier: identifier.trim(),
        password,
        rememberMe,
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

  const availableProviders = providers.data ?? []
  const pending = login.isPending || discovering

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Sign in</h1>
      </CardHeader>

      <CardContent>
        <div className="flex flex-col gap-6">
          {step === "identifier" ? (
            <form
              key="identifier"
              onSubmit={continueWithIdentifier}
              noValidate
              className="animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
            >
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
                    disabled={pending}
                    value={identifier}
                    onChange={(event) => setIdentifier(event.target.value)}
                  />
                </Field>

                {ssoError ? <ErrorText>{ssoError}</ErrorText> : null}

                <Button type="submit" disabled={pending}>
                  {discovering ? "Checking sign-in…" : "Continue"}
                </Button>
              </FieldGroup>
            </form>
          ) : (
            <div
              key="password"
              className="flex flex-col gap-6 animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
            >
              <div className="flex items-center justify-between gap-2 text-sm">
                <span className="truncate text-muted-foreground">
                  {identifier}
                </span>
                <Button
                  type="button"
                  variant="link"
                  size="sm"
                  className="h-auto p-0"
                  disabled={login.isPending}
                  onClick={() => {
                    setStep("identifier")
                    setPassword("")
                    setSsoError(undefined)
                  }}
                >
                  Change
                </Button>
              </div>

              <form onSubmit={submit} noValidate>
                <FieldGroup>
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

                  <Field className="my-1">
                    <div className="flex items-center gap-3">
                      <Checkbox
                        id="rememberMe"
                        name="rememberMe"
                        checked={rememberMe}
                        disabled={login.isPending}
                        onCheckedChange={(checked) =>
                          setRememberMe(checked === true)
                        }
                      />
                      <FieldLabel
                        htmlFor="rememberMe"
                        className="cursor-pointer text-sm font-normal"
                      >
                        Remember me
                      </FieldLabel>
                    </div>
                  </Field>

                  {login.isError ? <ErrorAlert error={login.error} /> : null}

                  {ssoError ? <ErrorText>{ssoError}</ErrorText> : null}

                  <Button type="submit" disabled={login.isPending}>
                    Sign in
                  </Button>
                </FieldGroup>
              </form>

              {availableProviders.length > 0 ? (
                <>
                  <FieldSeparator>OR</FieldSeparator>
                  <div className="flex flex-col gap-3">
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
                </>
              ) : null}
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
