import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "cn"
import { Slot } from "radix-ui"
import type * as React from "react"

const badgeVariants = cva(
  "group/badge inline-flex h-5 w-fit shrink-0 items-center justify-center gap-1 overflow-hidden rounded-4xl border border-transparent px-2 py-0.5 text-xs font-medium whitespace-nowrap transition-all focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5 aria-invalid:border-destructive aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 [&>svg]:pointer-events-none [&>svg]:size-3!",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground [a]:hover:bg-primary/80",
        secondary:
          "bg-secondary text-secondary-foreground [a]:hover:bg-secondary/80",
        destructive:
          "bg-destructive/10 text-destructive focus-visible:ring-destructive/20 dark:bg-destructive/20 dark:focus-visible:ring-destructive/40 [a]:hover:bg-destructive/20",
        outline:
          "border-border text-foreground [a]:hover:bg-muted [a]:hover:text-muted-foreground",
        ghost:
          "hover:bg-muted hover:text-muted-foreground dark:hover:bg-muted/50",
        link: "text-primary underline-offset-4 hover:underline",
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
      return "default"
    case "error":
      return "destructive"
    case "suspended":
      return "destructive"
    case "provisioning":
    case "deleting":
      return "secondary"
    default:
      return "outline"
  }
}

/// The badge variant for a node's connection state.
export function nodeStatusTone(status: string): BadgeVariant {
  switch (status) {
    case "online":
      return "default"
    case "maintenance":
      return "secondary"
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
      return "default"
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

export { Badge, type BadgeVariant, badgeVariants }
