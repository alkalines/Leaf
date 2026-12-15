import type * as React from "react"
import { cn } from "@/lib/utils"

type Tone = "default" | "success" | "warning" | "error" | "muted"

const tones: Record<Tone, string> = {
  default: "bg-primary/10 text-primary",
  success: "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400",
  warning: "bg-amber-500/10 text-amber-600 dark:text-amber-400",
  error: "bg-destructive/10 text-destructive",
  muted: "bg-muted text-muted-foreground",
}

function Badge({
  className,
  tone = "default",
  ...props
}: React.ComponentProps<"span"> & { tone?: Tone }) {
  return (
    <span
      data-slot="badge"
      data-tone={tone}
      className={cn(
        "inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-xs font-medium whitespace-nowrap",
        tones[tone],
        className,
      )}
      {...props}
    />
  )
}

/// The tone a server status renders with, so a list and a detail page agree.
function serverStatusTone(status: string): Tone {
  switch (status) {
    case "running":
      return "success"
    case "provisioning":
    case "deleting":
      return "warning"
    case "error":
      return "error"
    case "stopped":
      return "muted"
    default:
      return "default"
  }
}

/// The tone a node status renders with.
function nodeStatusTone(status: string): Tone {
  switch (status) {
    case "online":
      return "success"
    case "maintenance":
      return "warning"
    case "offline":
      return "muted"
    default:
      return "default"
  }
}

export { Badge, nodeStatusTone, serverStatusTone }
