import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "cn"
import { Slot } from "radix-ui"
import type * as React from "react"

const badgeVariants = cva(
  "group/badge inline-flex h-5 w-fit shrink-0 items-center justify-center gap-1 overflow-hidden rounded-sm border px-1.5 text-xs font-medium whitespace-nowrap transition-colors focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5 aria-invalid:border-destructive aria-invalid:ring-destructive/20 [&>svg]:pointer-events-none [&>svg]:size-3!",
  {
    variants: {
      variant: {
        default: "border-primary/40 text-primary",
        secondary: "border-border text-muted-foreground",
        success: "border-success/40 text-success",
        warning: "border-warning/40 text-warning",
        info: "border-info/40 text-info",
        destructive: "border-destructive/40 text-destructive",
        outline: "border-border text-foreground",
        ghost: "border-transparent text-muted-foreground",
        link: "border-transparent text-primary underline-offset-4 hover:underline",
      },
    },
    defaultVariants: {
      variant: "default",
    },
  },
)

function Badge({
  className,
  variant = "default",
  asChild = false,
  ...props
}: React.ComponentProps<"span"> &
  VariantProps<typeof badgeVariants> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "span"

  return (
    <Comp
      data-slot="badge"
      data-variant={variant}
      className={cn(badgeVariants({ variant }), className)}
      {...props}
    />
  )
}

/// The variants a status badge may take.
type BadgeVariant = NonNullable<VariantProps<typeof badgeVariants>["variant"]>

/// The badge variant for a server's provisioning state.
export function serverStatusTone(status: string): BadgeVariant {
  switch (status) {
    case "running":
      return "success"
    case "error":
    case "suspended":
      return "destructive"
    case "provisioning":
    case "deleting":
      return "warning"
    default:
      return "outline"
  }
}

/// The badge variant for a node's connection state.
export function nodeStatusTone(status: string): BadgeVariant {
  switch (status) {
    case "online":
      return "success"
    case "maintenance":
      return "warning"
    case "offline":
      return "destructive"
    default:
      return "outline"
  }
}

/// The badge variant for an extension's lifecycle state.
export function extensionStatusTone(status: string): BadgeVariant {
  switch (status) {
    case "enabled":
      return "success"
    case "errored":
    case "crashed":
    case "incompatible":
      return "destructive"
    case "disabled":
      return "secondary"
    default:
      return "outline"
  }
}

/// The badge variant for an on/off state such as an enabled provider or an
/// active notice.
export function activeStatusTone(active: boolean): BadgeVariant {
  return active ? "default" : "outline"
}

/// The badge variant for a quiescent flag such as maintenance or a running
/// update.
export function busyStatusTone(busy: boolean): BadgeVariant {
  return busy ? "secondary" : "outline"
}

/// The badge variant for an audit outcome.
export function auditOutcomeTone(outcome: string): BadgeVariant {
  switch (outcome) {
    case "success":
      return "default"
    case "failure":
    case "denied":
      return "destructive"
    case "interrupted":
    case "pending":
      return "secondary"
    default:
      return "outline"
  }
}

/// The badge variant for a panel health status.
export function healthTone(status: string): BadgeVariant {
  switch (status) {
    case "ok":
      return "outline"
    case "warning":
      return "secondary"
    case "failed":
      return "destructive"
    default:
      return "secondary"
  }
}

/// A compact status label whose variant comes from the state it names.
export function StatusBadge({
  tone,
  children,
  className,
}: {
  tone: BadgeVariant
  children: React.ReactNode
  className?: string
}) {
  return (
    <Badge variant={tone} className={className}>
      {children}
    </Badge>
  )
}

export { Badge, type BadgeVariant, badgeVariants }
