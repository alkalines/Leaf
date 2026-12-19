import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import {
  type LucideIcon,
  Pencil,
  Plus,
  Save,
  Shield,
  ShieldOff,
  SlidersHorizontal,
  Trash2,
} from "lucide-react"
import { useCallback, useEffect, useMemo, useRef, useState } from "react"
import {
  getServerFirewall,
  type RuleView,
  removeServerFirewall,
  type ServerView,
  setServerFirewallRules,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { PageHeader } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import {
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { toApiError } from "@/lib/api"

type FirewallMode = "simple" | "advanced"
type FirewallRuleRow = RuleView & { id: string }

const MODES: { value: FirewallMode; label: string; icon: LucideIcon }[] = [
  { value: "simple", label: "Simple", icon: Shield },
  { value: "advanced", label: "Advanced", icon: SlidersHorizontal },
]

const ACTION_OPTIONS = [
  { value: "allow", label: "Allow" },
  { value: "deny", label: "Deny" },
]

const PROTOCOL_OPTIONS = [
  { value: "tcp", label: "TCP" },
  { value: "udp", label: "UDP" },
  { value: "icmp", label: "ICMP" },
  { value: "any", label: "Any" },
]

const PORT_PRESETS = [
  { label: "SSH", port: "22" },
  { label: "Standard HTTP", port: "80" },
  { label: "Standard HTTPS", port: "443" },
  { label: "RDP", port: "3389" },
  { label: "MySQL", port: "3306" },
  { label: "PostgreSQL", port: "5432" },
]

const DEFAULT_SOURCE = "0.0.0.0/0"
const DEFAULT_DESTINATION = "0.0.0.0/0"
const DEFAULT_PORT = "22"

function allowRule(ports: string): RuleView {
  return {
    action: "allow",
    protocol: "tcp",
    source: DEFAULT_SOURCE,
    destination: DEFAULT_DESTINATION,
    ports,
  }
}

function pageRules(
  rows: FirewallRuleRow[],
  request: PageRequest,
): Page<FirewallRuleRow> {
  const filtered = filterItems(rows, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((rule) =>
          [
            rule.action,
            rule.source,
            rule.destination,
            rule.ports,
            rule.protocol,
          ]
            .join(" ")
            .toLowerCase()
            .includes(term),
        )
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

function RuleSelectCell({
  label,
  value,
  options,
  onChange,
}: {
  label: string
  value: string
  options: readonly { value: string; label: string }[]
  onChange: (value: string) => void
}) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger aria-label={label} className="w-full">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            {option.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}

function RuleTextCell({
  label,
  value,
  onCommit,
}: {
  label: string
  value: string
  onCommit: (value: string) => void
}) {
  const [draft, setDraft] = useState(value)

  useEffect(() => {
    setDraft(value)
  }, [value])

  const commit = () => {
    const next = draft.trim()
    if (next !== value) {
      onCommit(next)
    }
  }

  return (
    <Input
      aria-label={label}
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.currentTarget.blur()
        }
      }}
    />
  )
}

/// The server firewall page: a simple mode that allows ports or disables the
/// firewall, and an advanced mode whose rule fields edit inline in the table.
export function FirewallPanel({ server }: { server: ServerView }) {
  const queryClient = useQueryClient()
  const firewallKey = useMemo(
    () => ["server", server.id, "firewall"] as const,
    [server.id],
  )
  const firewall = useQuery({
    queryKey: firewallKey,
    queryFn: async () => {
      try {
        const { data } = await getServerFirewall({
          path: { id: server.id },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })
  const [mode, setMode] = useState<FirewallMode>("simple")
  const [editing, setEditing] = useState(false)
  const [addingPort, setAddingPort] = useState(false)
  const [rows, setRows] = useState<FirewallRuleRow[] | null>(null)
  const rowsRef = useRef<FirewallRuleRow[]>([])
  const nextRuleId = useRef(0)
  const [port, setPort] = useState("")
  const [confirmingDisable, setConfirmingDisable] = useState(false)

  const toRow = useCallback((rule: RuleView): FirewallRuleRow => {
    nextRuleId.current += 1

    return { ...rule, id: `rule-${nextRuleId.current}` }
  }, [])

  useEffect(() => {
    if (firewall.data && rows === null) {
      const initial = (firewall.data.rules ?? []).map(toRow)
      rowsRef.current = initial
      setRows(initial)
    }
  }, [firewall.data, rows, toRow])

  const saveRules = useMutation({
    mutationFn: async (next: FirewallRuleRow[]) => {
      const { data } = await setServerFirewallRules({
        path: { id: server.id },
        body: {
          rules: next.map((row) => ({
            action: row.action,
            source: row.source,
            destination: row.destination,
            ports: row.ports,
            protocol: row.protocol,
          })),
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      if (data) {
        queryClient.setQueryData(firewallKey, data)
      }
    },
    scope: { id: `server-firewall-${server.id}` },
  })
  const { mutate: mutateRules, reset: resetSaveRules } = saveRules

  const disable = useMutation({
    mutationFn: async () => {
      await removeServerFirewall({
        path: { id: server.id },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      rowsRef.current = []
      setRows([])
      void queryClient.invalidateQueries({ queryKey: firewallKey })
    },
    scope: { id: `server-firewall-${server.id}` },
  })

  const stageRules = useCallback((next: FirewallRuleRow[]) => {
    rowsRef.current = next
    setRows(next)
  }, [])

  const commitRules = useCallback(
    (next: FirewallRuleRow[], onSuccess?: () => void) => {
      stageRules(next)
      mutateRules(next, onSuccess ? { onSuccess } : undefined)
    },
    [stageRules, mutateRules],
  )

  const updateRule = useCallback(
    (id: string, patch: Partial<RuleView>) => {
      stageRules(
        rowsRef.current.map((row) =>
          row.id === id ? { ...row, ...patch } : row,
        ),
      )
    },
    [stageRules],
  )

  const removeRule = useCallback(
    (id: string) => {
      stageRules(rowsRef.current.filter((row) => row.id !== id))
    },
    [stageRules],
  )

  const removePort = useCallback(
    (id: string) => {
      commitRules(rowsRef.current.filter((row) => row.id !== id))
    },
    [commitRules],
  )

  const addRule = useCallback(
    (rule: RuleView) => {
      stageRules([...rowsRef.current, toRow(rule)])
    },
    [stageRules, toRow],
  )

  const openAddRule = () => {
    setPort("")
    resetSaveRules()
    setAddingPort(true)
  }

  const submitAddRule = () => {
    const ports = port.trim()
    if (ports === "") {
      return
    }
    commitRules([...rowsRef.current, toRow(allowRule(ports))], () => {
      setAddingPort(false)
      setPort("")
    })
  }

  const simpleColumns = useMemo<ColumnDef<DataGridFeatures, FirewallRuleRow>[]>(
    () => [
      {
        accessorKey: "ports",
        id: "ports",
        header: ({ column }) => (
          <DataGridColumnHeader title="Port" column={column} visibility />
        ),
        cell: ({ row }) => row.original.ports,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [],
  )

  const advancedColumns = useMemo<
    ColumnDef<DataGridFeatures, FirewallRuleRow>[]
  >(
    () => [
      {
        accessorKey: "action",
        id: "action",
        header: ({ column }) => (
          <DataGridColumnHeader title="Action" column={column} visibility />
        ),
        cell: ({ row }) =>
          editing ? (
            <RuleSelectCell
              label="Action"
              value={row.original.action}
              options={ACTION_OPTIONS}
              onChange={(action) => updateRule(row.original.id, { action })}
            />
          ) : (
            (ACTION_OPTIONS.find(
              (option) => option.value === row.original.action,
            )?.label ?? row.original.action)
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "source",
        id: "source",
        header: ({ column }) => (
          <DataGridColumnHeader title="Source" column={column} visibility />
        ),
        cell: ({ row }) =>
          editing ? (
            <RuleTextCell
              label="Source"
              value={row.original.source}
              onCommit={(source) => updateRule(row.original.id, { source })}
            />
          ) : (
            row.original.source
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "destination",
        id: "destination",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Destination"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) =>
          editing ? (
            <RuleTextCell
              label="Destination"
              value={row.original.destination}
              onCommit={(destination) =>
                updateRule(row.original.id, { destination })
              }
            />
          ) : (
            row.original.destination
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "ports",
        id: "ports",
        header: ({ column }) => (
          <DataGridColumnHeader title="Ports" column={column} visibility />
        ),
        cell: ({ row }) =>
          editing ? (
            <RuleTextCell
              label="Ports"
              value={row.original.ports}
              onCommit={(ports) => updateRule(row.original.id, { ports })}
            />
          ) : (
            row.original.ports
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        accessorKey: "protocol",
        id: "protocol",
        header: ({ column }) => (
          <DataGridColumnHeader title="Protocol" column={column} visibility />
        ),
        cell: ({ row }) =>
          editing ? (
            <RuleSelectCell
              label="Protocol"
              value={row.original.protocol}
              options={PROTOCOL_OPTIONS}
              onChange={(protocol) => updateRule(row.original.id, { protocol })}
            />
          ) : (
            (PROTOCOL_OPTIONS.find(
              (option) => option.value === row.original.protocol,
            )?.label ?? row.original.protocol)
          ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [editing, updateRule],
  )

  const simpleRowActions = (row: FirewallRuleRow): RowAction[] => [
    {
      label: "Remove",
      icon: Trash2,
      destructive: true,
      disabled: saveRules.isPending,
      onSelect: () => removePort(row.id),
    },
  ]

  const advancedRowActions = (row: FirewallRuleRow): RowAction[] => [
    {
      label: "Remove",
      icon: Trash2,
      destructive: true,
      disabled: saveRules.isPending,
      onSelect: () => removeRule(row.id),
    },
  ]

  const ruleRows = rows ?? []
  const rowsKey = ruleRows
    .map(
      (row) =>
        `${row.id}:${row.action}:${row.source}:${row.destination}:${row.ports}:${row.protocol}`,
    )
    .join("|")
  const error =
    firewall.error ??
    disable.error ??
    (addingPort ? undefined : saveRules.error)
  const loading = rows === null && !firewall.isError

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Firewall"
        description="Allow ports or manage the server's firewall rules."
        actions={
          <>
            <ButtonGroup aria-label="Firewall mode">
              {MODES.map((option) => {
                const Icon = option.icon

                return (
                  <Button
                    key={option.value}
                    type="button"
                    size="sm"
                    variant={mode === option.value ? "default" : "outline"}
                    aria-pressed={mode === option.value}
                    onClick={() => setMode(option.value)}
                  >
                    <Icon className="size-3.5" />
                    {option.label}
                  </Button>
                )
              })}
            </ButtonGroup>
            <Button
              type="button"
              size="sm"
              variant="destructive"
              disabled={disable.isPending || ruleRows.length === 0}
              onClick={() => setConfirmingDisable(true)}
            >
              <ShieldOff className="size-3.5" />
              Disable firewall
            </Button>
          </>
        }
      />
      <ErrorAlert error={error} />
      {loading ? (
        <p className="text-sm text-muted-foreground">Loading</p>
      ) : rows === null ? null : mode === "simple" ? (
        <ResourceTable
          title="Allowed ports"
          description="Ports opened by the firewall."
          columns={simpleColumns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.ports}
          queryKey={["server", server.id, "firewall", "rules", rowsKey]}
          query={async (request) => pageRules(ruleRows, request)}
          searchPlaceholder="Search ports…"
          rowActions={simpleRowActions}
          actions={[
            {
              label: "Add rule",
              icon: Plus,
              variant: "outline",
              onClick: openAddRule,
            },
          ]}
        />
      ) : (
        <ResourceTable
          title="Rules"
          description={
            editing
              ? "Edit rules directly in the table, then save."
              : "Rules applied to this server."
          }
          columns={advancedColumns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.ports}
          queryKey={["server", server.id, "firewall", "rules", rowsKey]}
          query={async (request) => pageRules(ruleRows, request)}
          searchPlaceholder="Search rules…"
          rowActions={advancedRowActions}
          showRowActions={editing}
          editable={editing}
          actions={
            editing
              ? [
                  {
                    label: "Add rule",
                    icon: Plus,
                    variant: "outline",
                    disabled: saveRules.isPending,
                    onClick: () => addRule(allowRule(DEFAULT_PORT)),
                  },
                  {
                    label: "Save",
                    icon: Save,
                    variant: "default",
                    disabled: saveRules.isPending,
                    onClick: () =>
                      commitRules(rowsRef.current, () => setEditing(false)),
                  },
                ]
              : [
                  {
                    label: "Edit",
                    icon: Pencil,
                    variant: "outline",
                    onClick: () => {
                      resetSaveRules()
                      setEditing(true)
                    },
                  },
                ]
          }
        />
      )}
      <FormSheet
        open={addingPort}
        onOpenChange={(open) => {
          setAddingPort(open)
          if (!open) {
            setPort("")
            resetSaveRules()
          }
        }}
        title="Add rule"
        description="Allow a TCP port from anywhere."
        submitLabel="Add rule"
        pending={saveRules.isPending}
        error={saveRules.error}
        onSubmit={submitAddRule}
      >
        <Field
          id="firewall-port"
          label="Port"
          value={port}
          onChange={setPort}
          required
        />
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium">Presets</span>
          <div className="flex flex-wrap gap-1.5">
            {PORT_PRESETS.map((preset) => (
              <Button
                key={preset.label}
                type="button"
                size="sm"
                variant={port === preset.port ? "default" : "outline"}
                aria-pressed={port === preset.port}
                onClick={() => setPort(preset.port)}
              >
                {preset.label} · {preset.port}
              </Button>
            ))}
          </div>
        </div>
      </FormSheet>
      <AlertDialog open={confirmingDisable} onOpenChange={setConfirmingDisable}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Disable firewall</AlertDialogTitle>
            <AlertDialogDescription>
              Are you sure? This removes every firewall rule from this server.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={disable.isPending}
              onClick={() =>
                disable.mutate(undefined, {
                  onSuccess: () => setConfirmingDisable(false),
                })
              }
            >
              Disable firewall
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
