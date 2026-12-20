import { useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
} from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { useVerifyLogin } from "@/features/sessions/hooks"
import { errorMessage, keys } from "@/lib/api"
import {
  clearTwoFactorMethods,
  readTwoFactorMethods,
  type TwoFactorMethod,
} from "@/lib/auth/two-factor-methods"
import { OtpField } from "../otp-field"
import { useIsHydrated } from "../use-is-hydrated"
import { clearChallengeToken, readChallengeToken } from "./challenge-storage"

type ChallengeMethod = TwoFactorMethod | "backup"

export type TwoFactorChallengeProps = {
  className?: string
  redirectTo?: string
}

/// Second-factor challenge that finishes a pending sign-in.
export function TwoFactorChallenge({
  className,
  redirectTo,
}: TwoFactorChallengeProps) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const verify = useVerifyLogin()
  const isHydrated = useIsHydrated()

  const [methods, setMethods] = useState<TwoFactorMethod[]>(() =>
    isHydrated ? readTwoFactorMethods() : ["totp", "otp"],
  )
  const [method, setMethod] = useState<ChallengeMethod>(
    () => methods[0] ?? "totp",
  )
  const [code, setCode] = useState("")
  const [backupCode, setBackupCode] = useState("")
  const [token, setToken] = useState("")

  useEffect(() => {
    const stored = readTwoFactorMethods()
    setMethods(stored)
    setMethod(stored[0] ?? "totp")
    setToken(readChallengeToken() ?? "")
  }, [])

  const isBackup = method === "backup"
  const codeLength = 6
  const disabled = verify.isPending || !token
  const canSubmit = isBackup
    ? backupCode.trim().length > 0
    : code.length === codeLength

  async function finish(event?: { preventDefault: () => void }) {
    event?.preventDefault()
    if (disabled || !canSubmit) return

    try {
      await verify.mutateAsync({
        token,
        code: isBackup ? backupCode.trim() : code,
      })
      clearTwoFactorMethods()
      clearChallengeToken()
      await queryClient.invalidateQueries({ queryKey: keys.me })
      void navigate({ to: redirectTo ?? "/" })
    } catch (error) {
      toast.error(errorMessage(error))
      setCode("")
      setBackupCode("")
    }
  }

  function switchMethod(next: ChallengeMethod) {
    setCode("")
    setBackupCode("")
    setMethod(next)
  }

  const alternatives: { key: ChallengeMethod; label: string }[] = [
    ...(method !== "totp" && methods.includes("totp")
      ? [{ key: "totp" as const, label: "Use authenticator app" }]
      : []),
    ...(method !== "otp" && methods.includes("otp")
      ? [{ key: "otp" as const, label: "Use emailed code" }]
      : []),
    ...(method !== "backup"
      ? [{ key: "backup" as const, label: "Use a backup code" }]
      : []),
  ]

  if (isHydrated && !token) {
    return (
      <Card className={cn("w-full max-w-sm", className)}>
        <CardHeader>
          <h1 className="text-xl font-semibold">Two-factor authentication</h1>
          <CardDescription>
            Start signing in again to receive a new challenge.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Button asChild variant="outline">
            <Link to="/auth/sign-in">Back to sign in</Link>
          </Button>
        </CardContent>
      </Card>
    )
  }

  return (
    <Card className={cn("w-full", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Two-factor authentication</h1>
        <CardDescription>
          {isBackup
            ? "Enter one of your recovery codes."
            : method === "otp"
              ? "Enter the code sent to your email."
              : "Enter the code from your authenticator app."}
        </CardDescription>
      </CardHeader>

      <CardContent>
        <form onSubmit={finish} className="flex flex-col gap-4">
          <FieldGroup>
            {isBackup ? (
              <Field
                key="backup"
                className="animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
              >
                <FieldLabel htmlFor="backup-code">Backup code</FieldLabel>
                <Input
                  id="backup-code"
                  autoComplete="one-time-code"
                  value={backupCode}
                  disabled={verify.isPending}
                  onChange={(event) => setBackupCode(event.target.value)}
                  required
                />
              </Field>
            ) : (
              <OtpField
                key={method}
                className="animate-in fade-in-0 duration-[160ms] ease-out motion-safe:slide-in-from-bottom-1 motion-safe:duration-200"
                label="Authentication code"
                length={codeLength}
                value={code}
                disabled={verify.isPending}
                onChange={setCode}
              />
            )}

            <div className="flex flex-col gap-3">
              <Button type="submit" disabled={disabled || !canSubmit}>
                Verify
              </Button>

              {alternatives.map((alternative) => (
                <Button
                  key={alternative.key}
                  type="button"
                  variant="ghost"
                  disabled={verify.isPending}
                  onClick={() => switchMethod(alternative.key)}
                >
                  {alternative.label}
                </Button>
              ))}
            </div>
          </FieldGroup>
        </form>

        <div className="mt-4 flex w-full flex-col items-center gap-3">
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
