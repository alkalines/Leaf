import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, RotateCcw } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type BackupView,
  createBackup,
  type DestinationView,
  listBackupDestinations,
  listServerBackups,
  restoreBackup,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { hasAnyPermission } from "@/components/admin/permissions"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption, useText } from "@/features/admin/kit"
import {
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useServer } from "./server"

const backupsKey = (serverId: string) =>
  ["server", serverId, "backups"] as const

async function fetchBackupsPage(
  serverId: string,
  request: PageRequest,
): Promise<Page<BackupView>> {
  try {
    const { data } = await listServerBackups({
      path: { id: serverId },
      throwOnError: true,
    })
    const backups = data?.data ?? []
    const filteredRows = filterItems(backups, request.filter)
    const term = request.search?.trim().toLowerCase() ?? ""
    const filtered =
      term === ""
        ? filteredRows
        : filteredRows.filter((backup) =>
            [backup.backup_type, backup.status, backup.created_at].some(
              (value) => value.toLowerCase().includes(term),
            ),
          )
    const start = (request.page - 1) * request.perPage

    return {
      data: filtered.slice(start, start + request.perPage),
      meta: {
        page: request.page,
        per_page: request.perPage,
        total: filtered.length,
      },
    }
  } catch (error) {
    throw toApiError(error)
  }
}

/// The server Backups page: backup history, restore, and manual backup creation.
export function BackupsPage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const session = useSession()
  const queryClient = useQueryClient()
  const account = session.data
  const canCreate = account
    ? hasAnyPermission(account, [
        "backup list",
        "backup create",
        "server update",
        "server delete",
        "server power",
      ])
    : false

  const [creating, setCreating] = useState(false)
  const [destinationId, setDestinationId] = useState("")
  const [backupType, setBackupType] = useText("manual")

  const destinations = useQuery({
    queryKey: ["resource", "backup-destinations"],
    enabled: creating,
    queryFn: async () => {
      try {
        const { data } = await listBackupDestinations({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const create = useMutation({
    mutationFn: async () => {
      await createBackup({
        body: {
          server_id: serverId,
          destination_id: destinationId,
          backup_type: backupType,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setDestinationId("")
      setBackupType("manual")
      void queryClient.invalidateQueries({ queryKey: backupsKey(serverId) })
    },
  })

  const restore = useMutation({
    mutationFn: async (id: string) => {
      await restoreBackup({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: backupsKey(serverId) })
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, BackupView>[]>(
    () => [
      {
        accessorKey: "backup_type",
        id: "type",
        header: ({ column }) => (
          <DataGridColumnHeader title="Type" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.backup_type}</span>
        ),
        minSize: 120,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => row.original.status,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "created",
        header: ({ column }) => (
          <DataGridColumnHeader title="Created" column={column} visibility />
        ),
        cell: ({ row }) => row.original.created_at,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "size",
        header: ({ column }) => (
          <DataGridColumnHeader title="Size" column={column} visibility />
        ),
        cell: ({ row }) => row.original.size_bytes,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  if (server.isError) {
    return (
      <p role="alert" className="text-sm text-destructive">
        {errorMessage(server.error)}
      </p>
    )
  }

  if (!server.data) {
    return <p className="text-sm text-muted-foreground">Loading</p>
  }

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={restore.error} />
      <ResourceTable
        title="Backups"
        description="Backups recorded for this server."
        columns={columns}
        getRowId={(backup) => backup.id}
        getRowLabel={(backup) => backup.id}
        queryKey={backupsKey(serverId)}
        query={(request) => fetchBackupsPage(serverId, request)}
        searchPlaceholder="Search backups…"
        filters={[
          { key: "backup_type", label: "Type", type: "text" },
          { key: "status", label: "Status", type: "text" },
          { key: "created_at", label: "Created", type: "text" },
          { key: "size_bytes", label: "Size", type: "text" },
        ]}
        rowActions={(backup) => {
          const actions: RowAction[] = [
            {
              label: "Restore",
              icon: RotateCcw,
              disabled: restore.isPending,
              onSelect: () => restore.mutate(backup.id),
            },
          ]
          return actions
        }}
        actions={
          canCreate
            ? [
                {
                  label: "Create backup",
                  icon: Plus,
                  variant: "outline",
                  onClick: () => setCreating(true),
                },
              ]
            : undefined
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create backup"
        description="Back up this server to a configured destination."
        submitLabel="Create"
        pending={create.isPending}
        error={create.error ?? destinations.error}
        onSubmit={() => create.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="backup-destination">Destination</Label>
          <SelectInput
            id="backup-destination"
            value={destinationId}
            onChange={setDestinationId}
          >
            <SelectOption value="">Pick a destination</SelectOption>
            {(destinations.data ?? []).map((destination: DestinationView) => (
              <SelectOption key={destination.id} value={destination.id}>
                {destination.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="backup-type"
          label="Type"
          value={backupType}
          onChange={setBackupType}
          required
        />
      </FormSheet>
    </div>
  )
}
