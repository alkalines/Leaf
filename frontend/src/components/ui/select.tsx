import { ChevronDownIcon } from "lucide-react"
import type * as React from "react"
import { cn } from "@/lib/utils"

/// A select the browser owns.
///
/// A native `<select>` rather than a composed menu: it keeps the keyboard, the
/// screen reader and the phone's own picker for free, and it is one element
/// instead of four that have to agree. Radix's composed select was the other
/// option; its controlled value did not update under React 19 in this project, so
/// the choice is the element the platform already ships.
///
/// The parts keep the shape the screens already use, so a screen changes only
/// where it passes its options.
type SelectProps = Omit<React.ComponentProps<"select">, "size"> & {
  /// The value shown when the caller's value matches no option.
  placeholder?: string
}

function Select({ className, children, ...props }: SelectProps) {
  return (
    <span className="relative block">
      <select
        data-slot="select"
        className={cn(
          "h-8 w-full appearance-none rounded-lg border border-input bg-transparent px-2.5 pr-8 text-sm outline-none",
          "focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50",
          "disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30",
          className,
        )}
        {...props}
      >
        {children}
      </select>
      <ChevronDownIcon className="pointer-events-none absolute top-1/2 right-2 size-4 -translate-y-1/2 opacity-50" />
    </span>
  )
}

/// One choice.
function SelectItem({
  value,
  children,
  ...props
}: React.ComponentProps<"option">) {
  return (
    <option data-slot="select-item" value={value} {...props}>
      {children}
    </option>
  )
}

export { Select, SelectItem }
