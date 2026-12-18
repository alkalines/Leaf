import type { ColumnDef } from "@tanstack/react-table"
import { ScrollText } from "lucide-react"
import type { ReactNode } from "react"
import { useState } from "react"
import type {
  AuditChangeView,
  AuditEntryView,
  AuditSubjectView,
} from "@/client"
import { DataGridCard } from "@/components/data-grid"
import { EmptyState } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge, type BadgeVariant } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { errorMessage } from "@/features/sessions/hooks"
import {
  type AuditFilters,
  type AuditScope,
  EMPTY_AUDIT_FILTERS,
  normalizeAuditFilters,
  useAuditFeed,
} from "./hooks"

const FILTER_FIELDS: readonly {
  key: keyof AuditFilters
  label: string
  placeholder: string
}[] = [
  { key: "category", label: "Category", placeholder: "admin, organization, …" },
  { key: "event", label: "Event", placeholder: "organization.updated" },
  { key: "outcome", label: "Outcome", placeholder: "success, failure, …" },
  { key: "actor_id", label: "Actor", placeholder: "Actor id" },
  {
    key: "organization_id",
    label: "Organization",
    placeholder: "Organization id",
  },
  {
    key: "subject_type",
    label: "Subject type",
    placeholder: "server, user, …",
  },
  { key: "subject_id", label: "Subject id", placeholder: "Subject id" },
  { key: "from", label: "From", placeholder: "RFC 3339 instant" },
  { key: "to", label: "To", placeholder: "RFC 3339 instant" },
]

function auditOutcomeTone(outcome: string): BadgeVariant {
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

function formatTimestamp(timestamp: string): string {
  const parsed = new Date(timestamp)

  return Number.isNaN(parsed.getTime()) ? timestamp : parsed.toLocaleString()
}

function formatValue(value: unknown): string {
  if (value === null || value === undefined) {
    return "—"
  }

  if (typeof value === "string") {
    return value
  }

  if (typeof value === "number" || typeof value === "boolean") {
    return String(value)
  }

  const encoded = JSON.stringify(value)
  return encoded ?? "—"
}

function formatProperties(properties: unknown): string {
  if (properties === null || properties === undefined) {
    return "None."
  }

  const encoded = JSON.stringify(properties, null, 2)
  if (encoded === undefined || encoded === "{}") {
    return "None."
  }

  return encoded
}

function subjectSummary(subjects: AuditSubjectView[]): string {
  if (subjects.length === 0) {
    return "—"
  }

  return subjects
    .map((subject) => subject.label ?? `${subject.kind}:${subject.id}`)
    .join(", ")
}

function DetailItem({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-sm break-words">{children}</dd>
    </div>
  )
}

function ChangeRow({ change }: { change: AuditChangeView }) {
  return (
    <li className="flex flex-col gap-2 rounded-md border p-3">
      <p className="text-sm font-medium">{change.field}</p>
      {change.redacted ? (
        <p className="text-xs text-muted-foreground">Secret value redacted</p>
      ) : (
        <dl className="grid gap-2 text-xs sm:grid-cols-2">
          <DetailItem label="Previous">
            {formatValue(change.previous)}
          </DetailItem>
          <DetailItem label="New">{formatValue(change.current)}</DetailItem>
        </dl>
      )}
    </li>
  )
}

/// The entry detail view: actor, context, subjects, changes, properties, and
/// outcome. It is read-only; entries are never edited or deleted.
export function AuditEntryDialog({
  entry,
  onOpenChange,
}: {
  entry: AuditEntryView | null
  onOpenChange: (open: boolean) => void
}) {
  if (!entry) {
    return null
  }

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Audit entry</DialogTitle>
          <DialogDescription>
            {entry.event} · {entry.outcome}
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-5 overflow-y-auto pr-1">
          <dl className="grid gap-3 rounded-lg border p-3 sm:grid-cols-2">
            <DetailItem label="Event">{entry.event}</DetailItem>
            <DetailItem label="Category">{entry.category}</DetailItem>
            <DetailItem label="Outcome">
              <Badge variant={auditOutcomeTone(entry.outcome)}>
                {entry.outcome}
              </Badge>
            </DetailItem>
            <DetailItem label="Source">{entry.source}</DetailItem>
            <DetailItem label="Occurred at">
              {formatTimestamp(entry.occurred_at)}
            </DetailItem>
            <DetailItem label="Recorded at">
              {formatTimestamp(entry.recorded_at)}
            </DetailItem>
            <DetailItem label="Sequence">{entry.sequence}</DetailItem>
            <DetailItem label="Event id">{entry.event_id}</DetailItem>
          </dl>

          <section className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Actor</h3>
            <dl className="grid gap-3 rounded-lg border p-3 sm:grid-cols-2">
              <DetailItem label="Kind">{entry.actor.kind}</DetailItem>
              <DetailItem label="Label">{entry.actor.label}</DetailItem>
              <DetailItem label="Actor id">{entry.actor.id ?? "—"}</DetailItem>
              <DetailItem label="Role">{entry.actor.role ?? "—"}</DetailItem>
              <DetailItem label="Authentication">
                {entry.actor.auth_method ?? "—"}
              </DetailItem>
              <DetailItem label="Token">
                {entry.actor.token_id ?? "—"}
              </DetailItem>
            </dl>
          </section>

          <section className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Context</h3>
            <dl className="grid gap-3 rounded-lg border p-3 sm:grid-cols-2">
              <DetailItem label="Organization">
                {entry.organization_id ?? "—"}
              </DetailItem>
              <DetailItem label="Server">{entry.server_id ?? "—"}</DetailItem>
              <DetailItem label="Node">{entry.node_id ?? "—"}</DetailItem>
              <DetailItem label="Address">{entry.ip ?? "—"}</DetailItem>
              <DetailItem label="User agent">
                {entry.user_agent ?? "—"}
              </DetailItem>
              <DetailItem label="Correlation id">
                {entry.correlation_id}
              </DetailItem>
              <DetailItem label="Intent id">
                {entry.intent_id ?? "—"}
              </DetailItem>
              <DetailItem label="Hash">{entry.hash}</DetailItem>
            </dl>
          </section>

          <section className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Subjects</h3>
            {entry.subjects.length === 0 ? (
              <p className="text-sm text-muted-foreground">No subjects.</p>
            ) : (
              <ul className="flex flex-col gap-1 rounded-lg border p-3">
                {entry.subjects.map((subject) => (
                  <li
                    key={`${subject.kind}-${subject.id}-${subject.label ?? ""}`}
                    className="text-sm"
                  >
                    <span className="font-medium">{subject.kind}</span>{" "}
                    <span className="text-muted-foreground">{subject.id}</span>
                    {subject.label ? (
                      <span className="text-muted-foreground">
                        {" "}
                        · {subject.label}
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Changes</h3>
            {entry.changes.length === 0 ? (
              <p className="text-sm text-muted-foreground">No field changes.</p>
            ) : (
              <ul className="flex flex-col gap-2">
                {entry.changes.map((change) => (
                  <ChangeRow
                    key={`${change.field}-${formatValue(change.previous)}-${formatValue(change.current)}`}
                    change={change}
                  />
                ))}
              </ul>
            )}
          </section>

          <section className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Properties</h3>
            <pre className="overflow-x-auto rounded-lg border p-3 text-xs whitespace-pre-wrap">
              {formatProperties(entry.properties)}
            </pre>
          </section>
        </div>
      </DialogContent>
    </Dialog>
  )
}

/// The shared audit list: server-side filters, the shared data grid, cursor
/// paging, and a read-only entry detail view. No view offers delete, prune, or
/// edit controls.
export function AuditLogView({
  scope,
  title,
  description,
  detailLoader,
  emptyTitle = "No audit entries",
  emptyDescription = "No entries match the current filters.",
}: {
  scope: AuditScope
  title: string
  description?: string
  detailLoader?: (entry: AuditEntryView) => Promise<AuditEntryView>
  emptyTitle?: string
  emptyDescription?: string
}) {
  const [draft, setDraft] = useState<AuditFilters>(EMPTY_AUDIT_FILTERS)
  const [filters, setFilters] = useState<AuditFilters>(EMPTY_AUDIT_FILTERS)
  const feed = useAuditFeed(scope, filters)
  const [selected, setSelected] = useState<AuditEntryView | null>(null)
  const [detailError, setDetailError] = useState<unknown>(null)
  const [detailPending, setDetailPending] = useState(false)

  const entries = feed.data?.pages.flatMap((page) => page.data) ?? []

  async function inspect(entry: AuditEntryView) {
    setDetailError(null)

    if (!detailLoader) {
      setSelected(entry)
      return
    }

    setDetailPending(true)
    try {
      setSelected(await detailLoader(entry))
    } catch (error) {
      setDetailError(error)
    } finally {
      setDetailPending(false)
    }
  }

  function applyFilters() {
    setFilters(normalizeAuditFilters(draft))
  }

  function clearFilters() {
    setDraft(EMPTY_AUDIT_FILTERS)
    setFilters(EMPTY_AUDIT_FILTERS)
  }

  const columns: ColumnDef<DataGridFeatures, AuditEntryView>[] = [
    {
      accessorKey: "occurred_at",
      id: "occurred_at",
      header: ({ column }) => (
        <DataGridColumnHeader title="Time" column={column} visibility />
      ),
      cell: ({ row }) => formatTimestamp(row.original.occurred_at),
      minSize: 170,
      enableSorting: true,
      enableHiding: false,
      enableResizing: true,
    },
    {
      accessorKey: "event",
      id: "event",
      header: ({ column }) => (
        <DataGridColumnHeader title="Event" column={column} visibility />
      ),
      cell: ({ row }) => (
        <span className="font-medium">{row.original.event}</span>
      ),
      minSize: 180,
      enableSorting: true,
      enableHiding: false,
      enableResizing: true,
    },
    {
      id: "category",
      header: ({ column }) => (
        <DataGridColumnHeader title="Category" column={column} visibility />
      ),
      cell: ({ row }) => (
        <Badge variant="secondary">{row.original.category}</Badge>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actor",
      header: ({ column }) => (
        <DataGridColumnHeader title="Actor" column={column} visibility />
      ),
      cell: ({ row }) => (
        <div className="flex min-w-0 flex-col">
          <span className="truncate">
            {row.original.actor.label || row.original.actor.kind}
          </span>
          <span className="truncate text-xs text-muted-foreground">
            {row.original.actor.kind}
            {row.original.actor.role ? ` · ${row.original.actor.role}` : ""}
          </span>
        </div>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "outcome",
      header: ({ column }) => (
        <DataGridColumnHeader title="Outcome" column={column} visibility />
      ),
      cell: ({ row }) => (
        <Badge variant={auditOutcomeTone(row.original.outcome)}>
          {row.original.outcome}
        </Badge>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "organization",
      header: ({ column }) => (
        <DataGridColumnHeader title="Organization" column={column} visibility />
      ),
      cell: ({ row }) => row.original.organization_id ?? "—",
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "subjects",
      header: ({ column }) => (
        <DataGridColumnHeader title="Subjects" column={column} visibility />
      ),
      cell: ({ row }) => subjectSummary(row.original.subjects),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actions",
      header: () => null,
      cell: ({ row }) => (
        <Button
          variant="outline"
          size="sm"
          disabled={detailPending}
          onClick={() => void inspect(row.original)}
        >
          Details
        </Button>
      ),
      size: 100,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

  return (
    <div className="flex flex-col gap-4">
      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-card p-4"
        onSubmit={(event) => {
          event.preventDefault()
          applyFilters()
        }}
      >
        {FILTER_FIELDS.map((field) => (
          <div key={field.key} className="flex flex-col gap-1.5">
            <Label htmlFor={`audit-${field.key}-filter`}>{field.label}</Label>
            <Input
              id={`audit-${field.key}-filter`}
              placeholder={field.placeholder}
              value={draft[field.key]}
              onChange={(event) =>
                setDraft({ ...draft, [field.key]: event.target.value })
              }
            />
          </div>
        ))}
        <Button type="submit">Filter</Button>
        <Button type="button" variant="outline" onClick={clearFilters}>
          Clear
        </Button>
      </form>

      {feed.error ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(feed.error)}
        </p>
      ) : null}
      {detailError ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(detailError)}
        </p>
      ) : null}

      {feed.isPending ? (
        <p className="text-sm text-muted-foreground">Loading audit entries…</p>
      ) : feed.isError ? null : entries.length === 0 ? (
        <EmptyState
          icon={ScrollText}
          title={emptyTitle}
          description={emptyDescription}
        />
      ) : (
        <>
          <DataGridCard
            title={title}
            description={description}
            columns={columns}
            data={entries}
            getRowId={(entry) => entry.id}
          />
          {feed.hasNextPage ? (
            <div className="flex justify-end">
              <Button
                variant="outline"
                disabled={feed.isFetchingNextPage}
                onClick={() => void feed.fetchNextPage()}
              >
                {feed.isFetchingNextPage ? "Loading more…" : "Load more"}
              </Button>
            </div>
          ) : null}
        </>
      )}

      <AuditEntryDialog
        entry={selected}
        onOpenChange={(open) => {
          if (!open) {
            setSelected(null)
          }
        }}
      />
    </div>
  )
}
