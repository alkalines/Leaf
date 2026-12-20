import { cn } from "cn"
import { Loader2Icon } from "lucide-react"

function Spinner({ className, ...props }: React.ComponentProps<"svg">) {
  return (
    // oxlint-disable jsx-a11y/prefer-tag-over-role -- the spinner is an icon with an explicit status role.
    <Loader2Icon
      data-slot="spinner"
      role="status"
      aria-label="Loading"
      className={cn("size-4 animate-spin", className)}
      {...props}
    />
    // oxlint-enable jsx-a11y/prefer-tag-over-role
  )
}

export { Spinner }
