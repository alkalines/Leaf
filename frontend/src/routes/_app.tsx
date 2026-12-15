import {
  createFileRoute,
  Link,
  Outlet,
  useRouter,
} from "@tanstack/react-router"
import { LayoutDashboard, LogOut, Server, User } from "lucide-react"
import { Button } from "@/components/ui/button"
import { requireSession } from "@/features/sessions/guard"
import { useLogout, useSession } from "@/features/sessions/hooks"

/// The authenticated area. The guard runs once, before the layout renders, so
/// no page has to remember to check.
export const Route = createFileRoute("/_app")({
  beforeLoad: async ({ context }) => {
    const session = await requireSession(context.queryClient)

    return { session }
  },
  component: AppLayout,
})

function AppLayout() {
  const session = useSession()
  const logout = useLogout()
  const router = useRouter()
  const account = session.data
  const isAdmin = account?.is_admin ?? false

  return (
    <div className="flex min-h-screen">
      <aside className="flex w-56 flex-col gap-1 border-r p-3">
        <Link
          to="/"
          className="mb-2 flex items-center gap-2 px-2 py-1 text-sm font-semibold"
        >
          <LayoutDashboard className="size-4" />
          Leaf
        </Link>

        <Link
          to="/"
          activeOptions={{ exact: true }}
          className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <LayoutDashboard className="size-4" />
          Dashboard
        </Link>
        <Link
          to="/servers"
          className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <Server className="size-4" />
          Servers
        </Link>
        <Link
          to="/account"
          className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
        >
          <User className="size-4" />
          Account
        </Link>

        {isAdmin ? (
          <>
            <p className="mt-3 px-2 text-xs font-medium text-muted-foreground">
              Administration
            </p>
            <Link
              to="/admin/nodes"
              className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
            >
              Nodes
            </Link>
            <Link
              to="/admin/users"
              className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:text-foreground"
            >
              Users
            </Link>
          </>
        ) : null}

        <div className="mt-auto flex flex-col gap-2">
          <p className="px-2 text-xs text-muted-foreground">{account?.email}</p>
          <Button
            variant="outline"
            size="sm"
            disabled={logout.isPending}
            onClick={() =>
              logout.mutate(undefined, {
                onSuccess: () => void router.navigate({ to: "/login" }),
              })
            }
          >
            <LogOut className="size-4" />
            Sign out
          </Button>
        </div>
      </aside>

      <main className="flex-1 p-6">
        <Outlet />
      </main>
    </div>
  )
}
