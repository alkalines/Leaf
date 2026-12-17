import { cn } from "cn"
import type { ComponentProps } from "react"
import { Appearance } from "@/components/auth/theme/appearance"
import { ChangeEmail } from "./change-email"
import { UserProfile } from "./user-profile"

export type AccountSettingsProps = {
  className?: string
}

/// Account settings cards: profile, email, and appearance.
export function AccountSettings({
  className,
  ...props
}: AccountSettingsProps & ComponentProps<"div">) {
  return (
    <div
      className={cn("flex w-full flex-col gap-4 md:gap-6", className)}
      {...props}
    >
      <UserProfile />
      <ChangeEmail />
      <Appearance />
    </div>
  )
}
