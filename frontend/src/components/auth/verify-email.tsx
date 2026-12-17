import { Link } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useRef, useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { FieldDescription } from "@/components/ui/field"
import { Spinner } from "@/components/ui/spinner"
import {
  errorMessage,
  useSendVerificationEmail,
  useVerifyEmail,
} from "@/features/sessions/hooks"

export type VerifyEmailProps = {
  className?: string
  token?: string
}

/// Verify an email token or request a fresh verification link.
export function VerifyEmail({ className, token }: VerifyEmailProps) {
  const verifyEmail = useVerifyEmail()
  const sendVerification = useSendVerificationEmail()
  const [cooldown, setCooldown] = useState(0)
  const started = useRef(false)

  useEffect(() => {
    if (!token || started.current) return
    started.current = true

    verifyEmail.mutate(token, {
      onSuccess: () => {
        toast.success("Email verified")
      },
    })
  }, [token, verifyEmail])

  useEffect(() => {
    if (cooldown <= 0) return undefined

    const interval = setInterval(() => {
      setCooldown((current) => (current > 0 ? current - 1 : 0))
    }, 1000)

    return () => clearInterval(interval)
  }, [cooldown])

  const isCoolingDown = cooldown > 0

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">Verify Email</h1>
      </CardHeader>

      <CardContent>
        <div className="flex flex-col gap-4">
          <FieldDescription>
            {token
              ? verifyEmail.isSuccess
                ? "Your email address is verified."
                : "Verifying your email address…"
              : "Check your email for a verification link."}
          </FieldDescription>

          {verifyEmail.isError ? (
            <p role="alert" className="text-sm text-destructive">
              {errorMessage(verifyEmail.error)}
            </p>
          ) : null}

          {token && verifyEmail.isPending ? <Spinner /> : null}

          {!token ? (
            <>
              {sendVerification.isError ? (
                <p role="alert" className="text-sm text-destructive">
                  {errorMessage(sendVerification.error)}
                </p>
              ) : null}
              <Button
                type="button"
                variant="outline"
                disabled={isCoolingDown || sendVerification.isPending}
                onClick={() =>
                  sendVerification.mutate(undefined, {
                    onSuccess: () => {
                      toast.success("Verification email sent!")
                      setCooldown(60)
                    },
                  })
                }
              >
                {sendVerification.isPending ? <Spinner /> : null}
                {isCoolingDown
                  ? `Resend in ${cooldown}s`
                  : "Resend verification email"}
              </Button>
            </>
          ) : null}
        </div>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            Already verified your email?{" "}
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              Sign in
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
