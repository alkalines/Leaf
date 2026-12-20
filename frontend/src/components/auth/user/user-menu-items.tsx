import { Link, useNavigate } from "@tanstack/react-router"
import {
  ArrowLeft,
  Briefcase,
  Globe,
  KeyRound,
  LogOut,
  Palette,
  Shield,
  ShieldUser,
  User2,
} from "lucide-react"
import { canAccessAdmin } from "@/components/admin/permissions"
import { ThemeToggleItem } from "@/components/auth/theme/theme-toggle-item"
import {
  DropdownMenuItem,
  DropdownMenuSeparator,
} from "@/components/ui/dropdown-menu"
import { useLogout, useSession } from "@/features/sessions/hooks"

export type UserMenuItemsProps = {
  inAdmin?: boolean
  onNavigate?: () => void
}

/// The account actions shared by the sidebar account menu and the
/// administration topbar: settings links, the administration entry, theme,
/// API keys, language, and sign out.
export function UserMenuItems({
  inAdmin = false,
  onNavigate,
}: UserMenuItemsProps) {
  const navigate = useNavigate()
  const logout = useLogout()
  const session = useSession()
  const account = session.data
  const showAdminEntry = inAdmin || Boolean(account && canAccessAdmin(account))

  async function signOut() {
    onNavigate?.()
    try {
      await logout.mutateAsync()
    } finally {
      await navigate({ to: "/auth/sign-in" })
    }
  }

  return (
    <>
      <DropdownMenuItem asChild>
        <Link to="/settings/account" onClick={onNavigate}>
          <User2 className="text-muted-foreground" />
          Account
        </Link>
      </DropdownMenuItem>
      <DropdownMenuItem asChild>
        <Link to="/settings/security" onClick={onNavigate}>
          <Shield className="text-muted-foreground" />
          Security
        </Link>
      </DropdownMenuItem>
      <DropdownMenuItem asChild>
        <Link to="/settings/appearance" onClick={onNavigate}>
          <Palette className="text-muted-foreground" />
          Appearance
        </Link>
      </DropdownMenuItem>
      <DropdownMenuItem asChild>
        <Link to="/settings/organizations" onClick={onNavigate}>
          <Briefcase className="text-muted-foreground" />
          Organizations
        </Link>
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      {showAdminEntry ? (
        <>
          {inAdmin ? (
            <DropdownMenuItem asChild>
              <Link to="/" onClick={onNavigate}>
                <ArrowLeft className="text-muted-foreground" />
                Leave Admin Dashboard
              </Link>
            </DropdownMenuItem>
          ) : (
            <DropdownMenuItem asChild>
              <Link to="/admin" onClick={onNavigate}>
                <ShieldUser className="text-muted-foreground" />
                Admin Dashboard
              </Link>
            </DropdownMenuItem>
          )}
          <DropdownMenuSeparator />
        </>
      ) : null}
      <ThemeToggleItem />
      <DropdownMenuItem asChild>
        <Link to="/settings/security" onClick={onNavigate}>
          <KeyRound className="text-muted-foreground" />
          API Keys
        </Link>
      </DropdownMenuItem>
      <DropdownMenuItem asChild>
        <Link to="/settings/account" onClick={onNavigate}>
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
        Logout
      </DropdownMenuItem>
    </>
  )
}
