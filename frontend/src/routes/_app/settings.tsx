import { createFileRoute, Link, Outlet } from "@tanstack/react-router"
import { Briefcase, Palette, ScrollText, Shield, User2 } from "lucide-react"
import { PageHeader } from "@/components/interface/primitives"

export const Route = createFileRoute("/_app/settings")({
  component: SettingsLayout,
})

const navItems = [
  { to: "/settings/account", label: "Account", icon: User2 },
  { to: "/settings/security", label: "Security", icon: Shield },
  { to: "/settings/appearance", label: "Appearance", icon: Palette },
  { to: "/settings/activity", label: "Activity", icon: ScrollText },
  { to: "/settings/organizations", label: "Organizations", icon: Briefcase },
] as const

const navClass =
  "flex items-center gap-2 rounded-md px-2.5 py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

function SettingsLayout() {
  return (
    <div className="flex w-full max-w-5xl flex-col gap-6">
      <PageHeader
        title="Settings"
        description="Manage your account, security, appearance, activity, and organizations."
      />
      <div className="flex flex-col gap-6 md:flex-row md:gap-8">
        <nav
          aria-label="Settings"
          className="flex shrink-0 flex-col gap-1 md:w-44"
        >
          {navItems.map((item) => {
            const Icon = item.icon
            return (
              <Link key={item.to} to={item.to} className={navClass}>
                <Icon className="size-4" />
                {item.label}
              </Link>
            )
          })}
        </nav>
        <div className="min-w-0 flex-1">
          <Outlet />
        </div>
      </div>
    </div>
  )
}
