import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { Eye, EyeOff } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import { errorMessage, useResetPassword } from "@/features/sessions/hooks"
import { PasswordStrengthMeter } from "./password-strength-meter"

export type ResetPasswordProps = {
  className?: string
  token?: string
  redirectTo?: string
}

/// Render the new-password form for a reset token from the emailed link.
export function ResetPassword({
  className,
  token,
  redirectTo,
}: ResetPasswordProps) {
  const navigate = useNavigate()
  const resetPassword = useResetPassword()
  const [password, setPassword] = useState("")
  const [confirmPassword, setConfirmPassword] = useState("")
  const [isPasswordVisible, setIsPasswordVisible] = useState(false)
  const [isConfirmPasswordVisible, setIsConfirmPasswordVisible] =
    useState(false)

  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault()

    if (!token) {
      toast.error("Invalid reset password token")
      return
    }

    if (password !== confirmPassword) {
      toast.error("Passwords do not match")
      return
    }

    resetPassword.mutate(
      { token, newPassword: password },
      {
        onSuccess: () => {
          toast.success("Password reset successfully")
          void navigate({
            to: "/auth/sign-in",
            search: redirectTo ? { redirectTo } : {},
          })
        },
      },
    )
  }

  if (!token) {
    return (
      <Card className={cn("w-full max-w-sm", className)}>
        <CardHeader>
          <h1 className="text-xl font-semibold">Reset Password</h1>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <p role="alert" className="text-sm text-destructive">
            Invalid reset password token
          </p>
          <Button asChild variant="outline">
            <Link to="/auth/sign-in">Back to sign in</Link>
          </Button>
        </CardContent>
      </Card>
    )
  }

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Reset Password</h1>
      </CardHeader>

      <CardContent>
        <form onSubmit={submit} noValidate>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="password">New password</FieldLabel>
              <InputGroup>
                <InputGroupInput
                  id="password"
                  name="password"
                  type={isPasswordVisible ? "text" : "password"}
                  autoComplete="new-password"
                  required
                  disabled={resetPassword.isPending}
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                />
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    aria-label={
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

            <Field>
              <FieldLabel htmlFor="confirmPassword">
                Confirm password
              </FieldLabel>
              <InputGroup>
                <InputGroupInput
                  id="confirmPassword"
                  name="confirmPassword"
                  type={isConfirmPasswordVisible ? "text" : "password"}
                  autoComplete="new-password"
                  required
                  disabled={resetPassword.isPending}
                  value={confirmPassword}
                  onChange={(event) => setConfirmPassword(event.target.value)}
                />
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    aria-label={
                      isConfirmPasswordVisible
                        ? "Hide password"
                        : "Show password"
                    }
                    onClick={() =>
                      setIsConfirmPasswordVisible((visible) => !visible)
                    }
                  >
                    {isConfirmPasswordVisible ? <EyeOff /> : <Eye />}
                  </InputGroupButton>
                </InputGroupAddon>
              </InputGroup>
            </Field>

            {resetPassword.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {errorMessage(resetPassword.error)}
              </p>
            ) : null}

            <Button type="submit" disabled={resetPassword.isPending}>
              Reset password
            </Button>
          </FieldGroup>
        </form>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              Back to sign in
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
