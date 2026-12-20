import { createLink } from "@tanstack/react-router"
import { cva } from "class-variance-authority"
import { cn } from "cn"
import { ChevronDown, ChevronsUpDown, type LucideIcon } from "lucide-react"
import type * as React from "react"
import type { ReactNode } from "react"
import { BrandLink } from "@/lib/branding"

const sidebarVariants = cva(
  "sticky top-0 z-30 flex shrink-0 flex-col gap-2 border-b bg-sidebar p-2 text-sidebar-foreground md:h-dvh md:border-r md:border-b-0 md:p-3",
  {
    variants: {
      width: {
        normal: "md:w-60",
        wide: "md:w-64",
      },
    },
    defaultVariants: { width: "normal" },
  },
)

const sidebarNavVariants = cva(
  "no-scrollbar flex items-center gap-1 overflow-x-auto",
  {
    variants: {
      variant: {
        sidebar: "md:flex-col md:items-stretch md:overflow-visible",
        top: "",
        fill: "md:min-h-0 md:flex-1 md:flex-col md:items-stretch md:overflow-x-hidden md:overflow-y-auto",
      },
    },
    defaultVariants: { variant: "sidebar" },
  },
)

const sidebarItemClass =
  "flex shrink-0 items-center gap-2 rounded-md px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground transition-colors hover:bg-muted hover:text-foreground data-[status=active]:bg-muted data-[status=active]:font-medium data-[status=active]:text-foreground"

/// The sidebar frame shared by the normal, administration, and server shells:
/// a sticky neutral column beside the content that stacks above it on narrow
/// screens.
export function Sidebar({
  width,
  className,
  children,
}: {
  width?: "normal" | "wide"
  className?: string
  children: ReactNode
}) {
  return (
    <aside
      data-slot="sidebar"
      className={cn(sidebarVariants({ width }), className)}
    >
      {children}
    </aside>
  )
}

/// The sidebar brand link: the installation logo and name opening the home
/// route, with an optional muted trailing label such as Admin.
export function SidebarBrand({
  to,
  label,
}: {
  to: "/" | "/admin"
  label?: string
}) {
  return (
    <BrandLink to={to} className="mb-1 px-2 py-1">
      {label ? (
        <span className="ml-auto text-xs text-muted-foreground">{label}</span>
      ) : null}
    </BrandLink>
  )
}

/// The sidebar navigation list: horizontal on narrow screens, or a vertical
/// stack on desktop; the top variant keeps it horizontal in the header, and
/// the fill variant scrolls inside a sidebar that shares its height.
export function SidebarNav({
  label,
  variant,
  className,
  children,
}: {
  label: string
  variant?: "sidebar" | "top" | "fill"
  className?: string
  children: ReactNode
}) {
  return (
    <nav
      data-slot="sidebar-nav"
      aria-label={label}
      className={cn(sidebarNavVariants({ variant }), className)}
    >
      {children}
    </nav>
  )
}

/// A collapsible sidebar category: the trigger toggles the nested list of
/// links below it.
export function SidebarGroup({
  label,
  icon: Icon,
  open,
  onToggle,
  controlsId,
  children,
}: {
  label: string
  icon: LucideIcon
  open: boolean
  onToggle: () => void
  controlsId: string
  children: ReactNode
}) {
  return (
    <div data-slot="sidebar-group" className="flex flex-col">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={controlsId}
        onClick={onToggle}
        className={sidebarItemClass}
      >
        <Icon className="size-4" />
        <span className="whitespace-nowrap">{label}</span>
        <ChevronDown
          className={cn(
            "ml-auto size-3.5 transition-transform duration-200 ease-out motion-reduce:transition-none",
            open && "rotate-180",
          )}
        />
      </button>
      <div
        className={cn(
          "grid transition-opacity duration-[160ms] ease-out motion-safe:transition-[grid-template-rows,opacity] motion-safe:duration-200",
          open ? "grid-rows-[1fr] opacity-100" : "grid-rows-[0fr] opacity-0",
        )}
      >
        <div
          id={controlsId}
          aria-hidden={!open}
          inert={!open}
          className="min-h-0 overflow-hidden"
        >
          <div className="ml-3 flex flex-col gap-0.5 border-l pt-0.5 pl-2">
            {children}
          </div>
        </div>
      </div>
    </div>
  )
}

function SidebarLinkAnchor({
  icon: Icon,
  className,
  children,
  ...props
}: React.ComponentProps<"a"> & { icon?: LucideIcon }) {
  return (
    <a
      data-slot="sidebar-link"
      {...props}
      className={cn(sidebarItemClass, className)}
    >
      {Icon ? <Icon className="size-4" /> : null}
      {children}
    </a>
  )
}

/// A sidebar navigation link with an optional leading icon and the shared
/// active state. Wrapping the anchor through `createLink` keeps `to` and
/// `params` type-checked against the generated route tree.
export const SidebarLink = createLink(SidebarLinkAnchor)

/// A content block inside the sidebar, used for the server identity and its
/// controls.
export function SidebarSection({
  className,
  children,
}: {
  className?: string
  children: ReactNode
}) {
  return (
    <div
      data-slot="sidebar-section"
      className={cn("flex flex-col gap-2", className)}
    >
      {children}
    </div>
  )
}

/// A sidebar heading row: the truncated title and optional trailing content
/// such as a status badge.
export function SidebarHeading({
  title,
  children,
}: {
  title: string
  children?: ReactNode
}) {
  return (
    <div
      data-slot="sidebar-heading"
      className="flex items-center gap-2 px-2 py-1 text-sm font-medium"
    >
      <span className="truncate">{title}</span>
      {children}
    </div>
  )
}

/// The sidebar bottom section pinned to the end of the column, separated from
/// the navigation by a border.
export function SidebarFooter({
  className,
  children,
}: {
  className?: string
  children: ReactNode
}) {
  return (
    <div
      data-slot="sidebar-footer"
      className={cn("mt-auto border-t pt-2", className)}
    >
      {children}
    </div>
  )
}

/// The bottom-of-sidebar menu trigger: the full-width identity row shared by
/// the account and organization menus, with a chevron marking it as a menu.
export function SidebarAccountTrigger({
  className,
  children,
  ...props
}: React.ComponentProps<"button">) {
  return (
    <button
      data-slot="sidebar-account-trigger"
      type="button"
      className={cn(
        "flex w-full min-w-0 items-center gap-2 rounded-lg border border-transparent px-2 py-2 text-left text-sm transition-colors hover:bg-muted focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-none",
        className,
      )}
      {...props}
    >
      {children}
      <ChevronsUpDown className="size-4 shrink-0 text-muted-foreground" />
    </button>
  )
}
