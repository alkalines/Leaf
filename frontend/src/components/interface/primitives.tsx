import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "cn"
import type { LucideIcon } from "lucide-react"
import type * as React from "react"
import { Card, CardFooter } from "@/components/ui/card"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { errorMessage } from "@/lib/api"

/// The heading block every screen opens with: one clear title, an optional
/// description, and the primary actions aligned to the right.
export function PageHeader({
  title,
  description,
  actions,
  eyebrow,
  className,
}: {
  title: string
  description?: string
  actions?: React.ReactNode
  eyebrow?: string
  className?: string
}) {
  return (
    <header
      data-slot="page-header"
      className={cn(
        "flex flex-wrap items-start justify-between gap-4",
        className,
      )}
    >
      <div className="flex min-w-0 flex-col gap-1">
        {eyebrow ? (
          <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            {eyebrow}
          </p>
        ) : null}
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
        {description ? (
          <p className="max-w-2xl text-sm text-muted-foreground">
            {description}
          </p>
        ) : null}
      </div>
      {actions ? (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      ) : null}
    </header>
  )
}

/// The restrained bordered surface every panel, form, and table sits on.
export function Surface({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="surface"
      className={cn(
        "rounded-md border bg-card text-card-foreground",
        className,
      )}
      {...props}
    />
  )
}

/// An error line shown inside a form or panel.
export function ErrorText({
  children,
  className,
}: {
  children: React.ReactNode
  className?: string
}) {
  return (
    <p role="alert" className={cn("text-sm text-destructive", className)}>
      {children}
    </p>
  )
}

/// An API failure rendered with the panel's own detail message.
export function ErrorAlert({
  error,
  className,
}: {
  error: unknown
  className?: string
}) {
  if (!error) {
    return null
  }

  return <ErrorText className={className}>{errorMessage(error)}</ErrorText>
}

/// The muted placeholder shown while a page's data loads.
export function LoadingText({
  children = "Loading",
  className,
}: {
  children?: React.ReactNode
  className?: string
}) {
  return (
    <p className={cn("text-sm text-muted-foreground", className)}>{children}</p>
  )
}

/// A titled group of settings rows with one bordered surface around them.
/// Pass `error` to show an API failure inside the surface, and
/// `surfaceClassName` when the body is free-form instead of divided rows.
export function SettingsGroup({
  title,
  description,
  actions,
  error,
  surfaceClassName,
  children,
  className,
}: {
  title: string
  description?: string
  actions?: React.ReactNode
  error?: unknown
  surfaceClassName?: string
  children: React.ReactNode
  className?: string
}) {
  return (
    <section
      data-slot="settings-group"
      className={cn("flex flex-col gap-3", className)}
    >
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-sm font-medium">{title}</h2>
          {description ? (
            <p className="max-w-2xl text-sm text-muted-foreground">
              {description}
            </p>
          ) : null}
        </div>
        {actions ? (
          <div className="flex shrink-0 items-center gap-2">{actions}</div>
        ) : null}
      </div>
      <Surface className={surfaceClassName ?? "divide-y divide-border"}>
        <ErrorAlert
          error={error}
          className={surfaceClassName ? undefined : "px-4 py-3"}
        />
        {children}
      </Surface>
    </section>
  )
}

/// The account and organization settings card: a small heading above one
/// bordered card, with an optional form wrapper and footer action row.
export function SettingsCard({
  title,
  onSubmit,
  footer,
  className,
  children,
}: {
  title: string
  onSubmit?: (event: React.FormEvent<HTMLFormElement>) => void
  footer?: React.ReactNode
  className?: string
  children: React.ReactNode
}) {
  const body = (
    <>
      {children}
      {footer ? <CardFooter>{footer}</CardFooter> : null}
    </>
  )

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">{title}</h2>
      <Card className={className}>
        {onSubmit ? (
          <form
            onSubmit={onSubmit}
            className="flex flex-col gap-(--card-spacing)"
          >
            {body}
          </form>
        ) : (
          body
        )}
      </Card>
    </div>
  )
}

/// One settings row: label and description on the left, the control on the
/// right. Stacks vertically on narrow screens.
export function SettingsRow({
  title,
  description,
  htmlFor,
  children,
  className,
}: {
  title: string
  description?: string
  htmlFor?: string
  children?: React.ReactNode
  className?: string
}) {
  return (
    <div
      data-slot="settings-row"
      className={cn(
        "flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between",
        className,
      )}
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {htmlFor ? (
          <label htmlFor={htmlFor} className="text-sm leading-snug font-medium">
            {title}
          </label>
        ) : (
          <p className="text-sm leading-snug font-medium">{title}</p>
        )}
        {description ? (
          <p className="text-sm text-muted-foreground">{description}</p>
        ) : null}
      </div>
      {children ? (
        <div className="flex shrink-0 items-center gap-2 sm:max-w-md sm:justify-end">
          {children}
        </div>
      ) : null}
    </div>
  )
}

/// A centered empty state inside a bordered surface: icon, title, short
/// explanation, and an optional action.
export function EmptyState({
  icon: Icon,
  title,
  description,
  action,
  className,
}: {
  icon: LucideIcon
  title: string
  description?: string
  action?: React.ReactNode
  className?: string
}) {
  return (
    <Empty
      data-slot="empty-state"
      className={cn(
        "rounded-md border border-solid bg-card p-6 text-balance",
        className,
      )}
    >
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <Icon />
        </EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        {description ? (
          <EmptyDescription>{description}</EmptyDescription>
        ) : null}
      </EmptyHeader>
      {action ? <EmptyContent>{action}</EmptyContent> : null}
    </Empty>
  )
}

const statCardVariants = cva(
  "flex flex-col gap-3 rounded-md border border-border bg-card p-4 text-card-foreground",
  {
    variants: {
      tone: {
        neutral: "",
        accent: "",
        info: "",
        success: "",
        warning: "",
        destructive: "",
      },
    },
    defaultVariants: { tone: "neutral" },
  },
)

const statValueTone: Record<
  NonNullable<VariantProps<typeof statCardVariants>["tone"]>,
  string
> = {
  neutral: "text-foreground",
  accent: "text-primary",
  info: "text-info",
  success: "text-success",
  warning: "text-warning",
  destructive: "text-destructive",
}

const statIconTone: Record<
  NonNullable<VariantProps<typeof statCardVariants>["tone"]>,
  string
> = {
  neutral: "text-muted-foreground",
  accent: "text-primary",
  info: "text-info",
  success: "text-success",
  warning: "text-warning",
  destructive: "text-destructive",
}

/// A compact summary card whose color is reserved for the key detail.
export function StatCard({
  label,
  value,
  hint,
  icon: Icon,
  tone = "neutral",
  action,
  className,
}: {
  label: string
  value: React.ReactNode
  hint?: string
  icon?: LucideIcon
  tone?: NonNullable<VariantProps<typeof statCardVariants>["tone"]>
  action?: React.ReactNode
  className?: string
}) {
  return (
    <div
      data-slot="stat-card"
      className={cn(statCardVariants({ tone }), className)}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          {Icon ? (
            <span
              className={cn(
                "flex size-7 shrink-0 items-center justify-center rounded-sm bg-muted [&_svg]:size-4",
                statIconTone[tone],
              )}
            >
              <Icon />
            </span>
          ) : null}
          <p className="truncate text-sm font-medium text-muted-foreground">
            {label}
          </p>
        </div>
        {action}
      </div>
      <p
        className={cn(
          "text-2xl font-semibold tracking-tight",
          statValueTone[tone],
        )}
      >
        {value}
      </p>
      {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
    </div>
  )
}
