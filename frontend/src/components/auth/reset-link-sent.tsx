import { Link } from "@tanstack/react-router"
import { cn } from "cn"
import { useEffect, useState } from "react"
import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { FieldDescription } from "@/components/ui/field"
import { useTranslation } from "@/lib/i18n"
import { useIsHydrated } from "./use-is-hydrated"

/** `sessionStorage` key the forgot-password form stores the submitted email under. */
export const RESET_LINK_SENT_STORAGE_KEY = "panel.reset-link-sent"

export type ResetLinkSentProps = {
  className?: string
}

/// Confirm that a password-reset email was requested.
export function ResetLinkSent({ className }: ResetLinkSentProps) {
  const { t } = useTranslation()
  const isHydrated = useIsHydrated()
  const [email, setEmail] = useState(
    (isHydrated && sessionStorage.getItem(RESET_LINK_SENT_STORAGE_KEY)) || "",
  )

  useEffect(() => {
    try {
      setEmail(sessionStorage.getItem(RESET_LINK_SENT_STORAGE_KEY) ?? "")
    } catch {
      setEmail("")
    }
  }, [])

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader>
        <h1 className="text-xl font-semibold">
          {t("auth.resetLinkSent.title")}
        </h1>
      </CardHeader>

      <CardContent>
        <div className="flex flex-col gap-4">
          <FieldDescription>
            {email
              ? t("auth.resetLinkSent.sentTo", { email })
              : t("auth.resetLinkSent.sent")}
          </FieldDescription>
        </div>

        <div className="mt-4 flex flex-col items-center gap-3">
          <FieldDescription className="text-center">
            {t("auth.forgot.remember")}{" "}
            <Link to="/auth/sign-in" className="underline underline-offset-4">
              {t("auth.signIn.submit")}
            </Link>
          </FieldDescription>
        </div>
      </CardContent>
    </Card>
  )
}
