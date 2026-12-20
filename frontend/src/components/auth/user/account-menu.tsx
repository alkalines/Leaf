import { cn } from "cn"
import { ChevronsUpDown } from "lucide-react"
import { useState } from "react"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { UserMenuItems } from "./user-menu-items"
import { UserView } from "./user-view"

/// The administration sidebar account menu: the same bottom-of-sidebar trigger
/// as the normal shell, without the organization list, and the account actions
/// with the way back to the normal dashboard.
export function AccountMenu({ className }: { className?: string }) {
  const [open, setOpen] = useState(false)

  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          aria-label="Account menu"
          className={cn(
            "flex w-full min-w-0 items-center gap-2 rounded-lg border border-transparent px-2 py-2 text-left text-sm transition-colors hover:bg-muted focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none",
            className,
          )}
        >
          <UserView className="min-w-0 flex-1" />
          <ChevronsUpDown className="size-4 shrink-0 text-muted-foreground" />
        </button>
      </DropdownMenuTrigger>

      <DropdownMenuContent
        className="min-w-64"
        align="start"
        side="top"
        sideOffset={6}
      >
        <DropdownMenuLabel className="text-sm font-normal">
          <UserView />
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        <UserMenuItems inAdmin onNavigate={() => setOpen(false)} />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
