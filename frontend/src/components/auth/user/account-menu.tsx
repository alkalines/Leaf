import { useState } from "react"
import { SidebarAccountTrigger } from "@/components/interface/sidebar"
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
        <SidebarAccountTrigger aria-label="Account menu" className={className}>
          <UserView className="min-w-0 flex-1" />
        </SidebarAccountTrigger>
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
