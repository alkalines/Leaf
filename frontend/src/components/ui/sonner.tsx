import type * as React from "react"
import { Toaster as SonnerToaster } from "sonner"

/// The shadcn wrapper around `sonner`, so a toast matches the theme.
function Toaster(props: React.ComponentProps<typeof SonnerToaster>) {
  return (
    <SonnerToaster
      data-slot="toaster"
      toastOptions={{
        classNames: {
          toast:
            "group rounded-lg border bg-background text-foreground shadow-lg",
          description: "text-muted-foreground",
          actionButton: "bg-primary text-primary-foreground",
          cancelButton: "bg-muted text-muted-foreground",
        },
      }}
      {...props}
    />
  )
}

export { Toaster }
