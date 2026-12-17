import { useQuery } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { Eye, EyeOff } from "lucide-react"
import { useState } from "react"
import { checkUsername } from "@/client"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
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
  useRegister,
} from "@/features/sessions/hooks"
import { PasswordStrengthMeter } from "./password-strength-meter"
import { storeChallengeToken } from "./two-factor/challenge-storage"

export type SignUpProps = {
  className?: string
  redirectTo?: string
  onSignUpSuccess?: () => void
}

/// Render the account registration form.
export function SignUp({
  className,
  redirectTo,
  onSignUpSuccess,
}: SignUpProps) {
  const navigate = useNavigate()
  const register = useRegister()
  const login = useLogin()
  const [email, setEmail] = useState("")
  const [username, setUsername] = useState("")
  const [displayName, setDisplayName] = useState("")
  const [password, setPassword] = useState("")
  const [isPasswordVisible, setIsPasswordVisible] = useState(false)
  const [submitted, setSubmitted] = useState(false)

  const target = redirectTo ?? "/"
  const normalizedUsername = username.trim().toLowerCase()
  const usernameFormatValid =
    normalizedUsername.length > 0 &&
    normalizedUsername.length <= 32 &&
    /^[a-z0-9][a-z0-9_-]*[a-z0-9]$/u.test(normalizedUsername)

  const availability = useQuery({
    queryKey: ["usernames", normalizedUsername, "availability"],
    queryFn: async () => {
      const { data } = await checkUsername({
        path: { username: normalizedUsername },
        throwOnError: true,
      })

      return data
    },
    enabled: submitted && usernameFormatValid,
    retry: false,
  })

  const pending = register.isPending || login.isPending
  const failure = register.error ?? login.error

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)

    register.mutate(
      {
        email: email.trim(),
        password,
        username: normalizedUsername === "" ? undefined : normalizedUsername,
        displayName: displayName.trim() === "" ? undefined : displayName.trim(),
      },
      {
        onSuccess: () => {
          login.mutate(
            { identifier: email.trim(), password },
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

                if (onSignUpSuccess) {
                  onSignUpSuccess()
                  return
                }

                void navigate({ to: target })
              },
            },
          )
        },
      },
    )
  }

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Create account</h1>
        <FieldDescription>
          The first account of a fresh panel administers it.
        </FieldDescription>
      </CardHeader>

      <CardContent>
        <form onSubmit={submit} noValidate>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="email">Email</FieldLabel>
              <Input
                id="email"
                name="email"
                type="email"
                autoComplete="email"
                required
                disabled={pending}
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </Field>

            <Field>
              <FieldLabel htmlFor="username">Username</FieldLabel>
              <Input
                id="username"
                name="username"
                type="text"
                autoComplete="username"
                placeholder="Optional"
                disabled={pending}
                value={username}
                onChange={(event) => setUsername(event.target.value)}
              />
              {submitted &&
              normalizedUsername !== "" &&
              !usernameFormatValid ? (
                <p role="alert" className="text-sm text-destructive">
                  Use 3–32 lowercase letters, digits, hyphens, or underscores.
                </p>
              ) : null}
              {availability.data && !availability.data.available ? (
                <p role="alert" className="text-sm text-destructive">
                  Username is already taken. Please try another.
                </p>
              ) : null}
            </Field>

            <Field>
              <FieldLabel htmlFor="displayName">Display name</FieldLabel>
              <Input
                id="displayName"
                name="displayName"
                type="text"
                autoComplete="name"
                placeholder="Optional"
                disabled={pending}
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
              />
            </Field>

            <Field>
              <FieldLabel htmlFor="password">Password</FieldLabel>
              <InputGroup>
                <InputGroupInput
                  id="password"
                  name="password"
                  type={isPasswordVisible ? "text" : "password"}
                  autoComplete="new-password"
                  required
                  disabled={pending}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                />
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    aria-label={
                      isPasswordVisible ? "Hide password" : "Show password"
                    }
                    title={
                      isPasswordVisible ? "Hide password" : "Show password"
                    }
                    onClick={() => setIsPasswordVisible((visible) => !visible)}
                  >
                    {isPasswordVisible ? <EyeOff /> : <Eye />}
                  </InputGroupButton>
                </InputGroupAddon>
              </InputGroup>
              <PasswordStrengthMeter password={password} />
            </Field>

            {failure ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(failure)}
              </p>
            ) : null}

            <Button type="submit" disabled={pending}>
              {pending ? "Creating" : "Create account"}
            </Button>
          </FieldGroup>
        </form>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            Already have an account?{" "}
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              Sign in
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
