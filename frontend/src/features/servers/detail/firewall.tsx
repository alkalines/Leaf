// server-paging: allowed — firewall rules are an inline list saved as a whole
import { useMutation, useQueryClient } from "@tanstack/react-query"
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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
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
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, useQueryData } from "@/features/admin/kit"
import { clientPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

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
  const firewall = useQueryData(firewallKey, async () => {
    const { data } = await getServerFirewall({
      path: { id: server.id },
      throwOnError: true,
    })
    return data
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
    () =>
      tableColumns<FirewallRuleRow>([
        {
          id: "ports",
          accessorKey: "ports",
          title: "Port",
          cell: (row) => row.ports,
          hideable: false,
        },
      ]),
    [],
  )

  const advancedColumns = useMemo<
    ColumnDef<DataGridFeatures, FirewallRuleRow>[]
  >(
    () =>
      tableColumns<FirewallRuleRow>([
        {
          id: "action",
          accessorKey: "action",
          title: "Action",
          cell: (row) =>
            editing ? (
              <RuleSelectCell
                label="Action"
                value={row.action}
                options={ACTION_OPTIONS}
                onChange={(action) => updateRule(row.id, { action })}
              />
            ) : (
              (ACTION_OPTIONS.find((option) => option.value === row.action)
                ?.label ?? row.action)
            ),
        },
        {
          id: "source",
          accessorKey: "source",
          title: "Source",
          cell: (row) =>
            editing ? (
              <RuleTextCell
                label="Source"
                value={row.source}
                onCommit={(source) => updateRule(row.id, { source })}
              />
            ) : (
              row.source
            ),
        },
        {
          id: "destination",
          accessorKey: "destination",
          title: "Destination",
          cell: (row) =>
            editing ? (
              <RuleTextCell
                label="Destination"
                value={row.destination}
                onCommit={(destination) => updateRule(row.id, { destination })}
              />
            ) : (
              row.destination
            ),
        },
        {
          id: "ports",
          accessorKey: "ports",
          title: "Ports",
          cell: (row) =>
            editing ? (
              <RuleTextCell
                label="Ports"
                value={row.ports}
                onCommit={(ports) => updateRule(row.id, { ports })}
              />
            ) : (
              row.ports
            ),
        },
        {
          id: "protocol",
          accessorKey: "protocol",
          title: "Protocol",
          cell: (row) =>
            editing ? (
              <RuleSelectCell
                label="Protocol"
                value={row.protocol}
                options={PROTOCOL_OPTIONS}
                onChange={(protocol) => updateRule(row.id, { protocol })}
              />
            ) : (
              (PROTOCOL_OPTIONS.find((option) => option.value === row.protocol)
                ?.label ?? row.protocol)
            ),
        },
      ]),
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
  const headerActions = (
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
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={error} />
      {loading ? (
        <LoadingText />
      ) : rows === null ? null : mode === "simple" ? (
        <ResourceTable
          title="Firewall"
          description="Ports opened by the firewall."
          headerActions={headerActions}
          columns={simpleColumns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.ports}
          queryKey={["server", server.id, "firewall", "rules", rowsKey]}
          query={async (request) =>
            clientPage(ruleRows, request, (rule) =>
              [
                rule.action,
                rule.source,
                rule.destination,
                rule.ports,
                rule.protocol,
              ].join(" "),
            )
          }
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
          title="Firewall"
          description={
            editing
              ? "Edit rules directly in the table, then save."
              : "Rules applied to this server."
          }
          headerActions={headerActions}
          columns={advancedColumns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.ports}
          queryKey={["server", server.id, "firewall", "rules", rowsKey]}
          query={async (request) =>
            clientPage(ruleRows, request, (rule) =>
              [
                rule.action,
                rule.source,
                rule.destination,
                rule.ports,
                rule.protocol,
              ].join(" "),
            )
          }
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
      <ConfirmDialog
        open={confirmingDisable}
        onOpenChange={setConfirmingDisable}
        title="Disable firewall"
        description={
          "Are you sure? This removes every firewall rule from this server."
        }
        confirmLabel="Disable firewall"
        pending={disable.isPending}
        onConfirm={() =>
          disable.mutate(undefined, {
            onSuccess: () => setConfirmingDisable(false),
          })
        }
      />
    </div>
  )
}
