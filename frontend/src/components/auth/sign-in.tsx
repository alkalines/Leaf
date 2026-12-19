import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { Eye, EyeOff } from "lucide-react"
import { useState } from "react"
import { listSignInProviders, startSsoSignIn } from "@/client"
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
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import {
  errorMessage,
  isChallengeView,
  useLogin,
} from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"
import { storeChallengeToken } from "./two-factor/challenge-storage"

export type SignInProps = {
  className?: string
  redirectTo?: string
}

/// Render the panel sign-in form for an email or username.
export function SignIn({ className, redirectTo }: SignInProps) {
  const navigate = useNavigate()
  const login = useLogin()
  const { t } = useTranslation()
  const providers = useQuery({
    queryKey: ["sso", "sign-in-providers"],
    queryFn: async () => {
      const { data } = await listSignInProviders({ throwOnError: true })

      return data?.data ?? []
    },
    retry: false,
  })
  const [identifier, setIdentifier] = useState("")
  const [password, setPassword] = useState("")
  const [rememberMe, setRememberMe] = useState(false)
  const [isPasswordVisible, setIsPasswordVisible] = useState(false)
  const [ssoError, setSsoError] = useState<string | undefined>(undefined)

  const target = redirectTo ?? "/"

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

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">{t("auth.signIn.title")}</h1>
      </CardHeader>

      <CardContent>
        <div className="flex flex-col gap-6">
          <form onSubmit={submit} noValidate>
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="identifier">
                  {t("auth.signIn.identifier")}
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
                <FieldLabel htmlFor="password">
                  {t("auth.signIn.password")}
                </FieldLabel>
                <InputGroup>
                  <InputGroupInput
                    id="password"
                    name="password"
                    type={isPasswordVisible ? "text" : "password"}
                    autoComplete="current-password"
                    required
                    disabled={login.isPending}
                    value={password}
                    onChange={(event) => setPassword(event.target.value)}
                  />
                  <InputGroupAddon align="inline-end">
                    <InputGroupButton
                      size="icon-xs"
                      aria-label={
                        isPasswordVisible
                          ? t("auth.signIn.hidePassword")
                          : t("auth.signIn.showPassword")
                      }
                      title={
                        isPasswordVisible
                          ? t("auth.signIn.hidePassword")
                          : t("auth.signIn.showPassword")
                      }
                      onClick={() =>
                        setIsPasswordVisible((visible) => !visible)
                      }
                    >
                      {isPasswordVisible ? <EyeOff /> : <Eye />}
                    </InputGroupButton>
                  </InputGroupAddon>
                </InputGroup>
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
                    {t("auth.signIn.rememberMe")}
                  </FieldLabel>
                </div>
              </Field>

              {login.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(login.error)}
                </p>
              ) : null}

              {ssoError ? (
                <p role="alert" className="text-sm text-destructive">
                  {ssoError}
                </p>
              ) : null}

              <Button type="submit" disabled={login.isPending}>
                {t("auth.signIn.submit")}
              </Button>
            </FieldGroup>
          </form>

          {availableProviders.length > 0 ? (
            <>
              <FieldSeparator>{t("auth.signIn.or")}</FieldSeparator>
              <div className="flex flex-col gap-3">
                {availableProviders.map((provider) => (
                  <Button
                    key={provider.provider_id}
                    type="button"
                    variant="outline"
                    onClick={() => signInWithProvider(provider.provider_id)}
                  >
                    {t("auth.signIn.continueWith")} {provider.provider_id}
                  </Button>
                ))}
              </div>
            </>
          ) : null}
        </div>

        <div className="mt-4 flex flex-col items-center gap-3">
          <Link
            to="/auth/forgot-password"
            className="self-center text-sm underline-offset-4 hover:underline"
          >
            {t("auth.signIn.forgotPassword")}
          </Link>

          <FieldDescription className="text-center">
            {t("auth.signIn.needAccount")}{" "}
            <Link to="/auth/sign-up" className="underline underline-offset-4">
              {t("auth.signIn.signUp")}
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
