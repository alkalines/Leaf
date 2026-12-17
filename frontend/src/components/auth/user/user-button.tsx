import { Link, useNavigate } from "@tanstack/react-router"
import { cn } from "cn"
import {
  Briefcase,
  Globe,
  KeyRound,
  LayoutDashboard,
  LogOut,
  Palette,
  Shield,
  User2,
} from "lucide-react"
import { useState } from "react"
import { canAccessAdmin } from "@/components/admin/permissions"
import { ThemeToggleItem } from "@/components/auth/theme/theme-toggle-item"
import { buttonVariants } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { useLogout, useSession } from "@/features/sessions/hooks"
import { UserAvatar } from "./user-avatar"
import { UserView } from "./user-view"

export type UserButtonProps = {
  className?: string
  align?: "center" | "end" | "start"
  side?: "top" | "right" | "bottom" | "left"
  sideOffset?: number
  inAdmin?: boolean
}

/// The topbar account menu: the trigger is only the account icon, while the
/// menu holds identity, account and settings links, theme and language, the
/// administration entry for administrators, and sign out.
export function UserButton({
  className,
  align = "end",
  side = "bottom",
  sideOffset = 6,
  inAdmin = false,
}: UserButtonProps) {
  const navigate = useNavigate()
  const logout = useLogout()
  const session = useSession()
  const account = session.data
  const [menuOpen, setMenuOpen] = useState(false)

  async function signOut() {
    try {
      await logout.mutateAsync()
    } finally {
      await navigate({ to: "/auth/sign-in" })
    }
  }

  return (
    <DropdownMenu open={menuOpen} onOpenChange={setMenuOpen}>
      <DropdownMenuTrigger
        aria-label="Account menu"
        className={cn(
          buttonVariants({ variant: "ghost", size: "icon" }),
          "rounded-full",
          className,
        )}
      >
        <UserAvatar className="size-8" />
      </DropdownMenuTrigger>

      <DropdownMenuContent
        className="min-w-64"
        side={side}
        sideOffset={sideOffset}
        align={align}
      >
        <DropdownMenuLabel className="text-sm font-normal">
          <UserView />
        </DropdownMenuLabel>
        <DropdownMenuSeparator />

        <DropdownMenuItem asChild>
          <Link to="/settings/account" onClick={() => setMenuOpen(false)}>
            <User2 className="text-muted-foreground" />
            Account
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link to="/settings/security" onClick={() => setMenuOpen(false)}>
            <Shield className="text-muted-foreground" />
            Security
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link to="/settings/appearance" onClick={() => setMenuOpen(false)}>
            <Palette className="text-muted-foreground" />
            Appearance
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link to="/settings/organizations" onClick={() => setMenuOpen(false)}>
            <Briefcase className="text-muted-foreground" />
            Organizations
          </Link>
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <ThemeToggleItem />
        {!inAdmin && account && canAccessAdmin(account) ? (
          <DropdownMenuItem asChild className="font-medium">
            <Link to="/admin" onClick={() => setMenuOpen(false)}>
              <span className="flex size-6 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">
                <LayoutDashboard className="size-3.5" />
              </span>
              <span>Admin dashboard</span>
              <span
                aria-hidden="true"
                className="ml-auto text-xs text-muted-foreground"
              >
                →
              </span>
            </Link>
          </DropdownMenuItem>
        ) : null}
        <DropdownMenuItem asChild>
          <Link to="/settings/security" onClick={() => setMenuOpen(false)}>
            <KeyRound className="text-muted-foreground" />
            API keys
          </Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link to="/settings/account" onClick={() => setMenuOpen(false)}>
            <Globe className="text-muted-foreground" />
            <span>Language</span>
            <span className="ml-auto text-xs text-muted-foreground">
              {account?.language ?? "en-US"}
            </span>
          </Link>
        </DropdownMenuItem>

        <DropdownMenuSeparator />
        <DropdownMenuItem
          disabled={logout.isPending || session.isPending}
          onClick={() => void signOut()}
        >
          <LogOut className="text-muted-foreground" />
          Sign out
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
