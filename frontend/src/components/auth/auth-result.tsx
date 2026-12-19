import { Link } from "@tanstack/react-router"
import { cn } from "cn"
import { CircleCheckIcon, CircleXIcon } from "lucide-react"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { useTranslation } from "@/lib/i18n"

export type AuthResultProps = {
  className?: string
  intent: "danger" | "success"
  title?: string
  description?: string
  redirectTo?: string
}

/// Show the outcome of an authentication callback or error.
export function AuthResult({
  className,
  intent,
  title,
  description,
  redirectTo,
}: AuthResultProps) {
  const { t } = useTranslation()
  const Icon = intent === "success" ? CircleCheckIcon : CircleXIcon
  const target = redirectTo?.startsWith("/") ? redirectTo : "/"

  return (
    <Card className={cn("w-full max-w-sm", className)}>
      <CardHeader className="justify-items-center text-center">
        <Icon
          aria-hidden="true"
          className={cn(
            "mb-1 size-10",
            intent === "success" ? "text-primary" : "text-destructive",
          )}
        />
        <CardTitle className="text-xl">
          {title ??
            (intent === "success"
              ? t("auth.result.allSet")
              : t("auth.result.wentWrong"))}
        </CardTitle>
        <CardDescription>
          {description ??
            (intent === "success"
              ? t("auth.result.success")
              : t("auth.result.failure"))}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <Button asChild className="w-full">
          <Link to={intent === "success" ? target : "/auth/sign-in"}>
            {intent === "success"
              ? t("auth.result.continue")
              : t("auth.result.signIn")}
          </Link>
        </Button>
      </CardContent>
    </Card>
  )
}

export function AuthCallback(props: Omit<AuthResultProps, "intent">) {
  return <AuthResult {...props} intent="success" />
}

export function AuthError(props: Omit<AuthResultProps, "intent">) {
  return <AuthResult {...props} intent="danger" />
}
