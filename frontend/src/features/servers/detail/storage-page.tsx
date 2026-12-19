import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Unlink } from "lucide-react"
import { useMemo } from "react"
import {
  detachVolume,
  listServerDisks,
  listServerVolumes,
  type ServerDiskView,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { hasPermission } from "@/components/admin/permissions"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useServer } from "./server"

type StorageRow = {
  id: string
  name: string
  kind: "Volume" | "Disk"
  pool_id: string
  size_gb: number
  format: string
  volumeId?: string
}

async function fetchStoragePage(
  serverId: string,
  includeDisks: boolean,
  request: PageRequest,
): Promise<Page<StorageRow>> {
  try {
    const [volumes, disks] = await Promise.all([
      listServerVolumes({ path: { id: serverId }, throwOnError: true }).then(
        (response) => response.data?.data ?? [],
      ),
      includeDisks
        ? listServerDisks({ path: { id: serverId }, throwOnError: true }).then(
            (response) => response.data?.data ?? [],
          )
        : Promise.resolve<ServerDiskView[]>([]),
    ])
    const rows: StorageRow[] = [
      ...volumes.map((volume) => ({
        id: `volume-${volume.id}`,
        name: volume.name,
        kind: "Volume" as const,
        pool_id: volume.pool_id,
        size_gb: volume.size_gb,
        format: volume.format,
        volumeId: volume.id,
      })),
      ...disks.map((disk) => ({
        id: `disk-${disk.name}`,
        name: disk.name,
        kind: "Disk" as const,
        pool_id: disk.pool_id,
        size_gb: disk.size_gb,
        format: disk.format,
      })),
    ]
    const filteredRows = filterItems(rows, request.filter)
    const term = request.search?.trim().toLowerCase() ?? ""
    const filtered =
      term === ""
        ? filteredRows
        : filteredRows.filter((row) =>
            [row.name, row.kind, row.pool_id, row.format].some((value) =>
              value.toLowerCase().includes(term),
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

/// The server Volumes & Disks page: attached volumes and disks in one table.
export function StoragePage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const session = useSession()
  const queryClient = useQueryClient()
  const account = session.data
  const canViewDisks = account ? hasPermission(account, "storage view") : false

  const detach = useMutation({
    mutationFn: async (volumeId: string) => {
      await detachVolume({
        path: { id: volumeId },
        body: { hot_unplug: false },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ["server", serverId, "storage"],
      })
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, StorageRow>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "pool",
        header: ({ column }) => (
          <DataGridColumnHeader title="Pool" column={column} visibility />
        ),
        cell: ({ row }) => row.original.pool_id,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "size",
        header: ({ column }) => (
          <DataGridColumnHeader title="Size GB" column={column} visibility />
        ),
        cell: ({ row }) => row.original.size_gb,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "format",
        header: ({ column }) => (
          <DataGridColumnHeader title="Format" column={column} visibility />
        ),
        cell: ({ row }) => row.original.format,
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
      <ErrorAlert error={detach.error} />
      <ResourceTable
        title="Volumes & Disks"
        description="Volumes and disks attached to this server."
        columns={columns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["server", serverId, "storage"]}
        query={(request) => fetchStoragePage(serverId, canViewDisks, request)}
        searchPlaceholder="Search volumes and disks…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "kind", label: "Kind", type: "text" },
          { key: "pool_id", label: "Pool", type: "text" },
          { key: "size_gb", label: "Size GB", type: "text" },
          { key: "format", label: "Format", type: "text" },
        ]}
        rowActions={(row) => {
          if (!row.volumeId) {
            return []
          }
          const actions: RowAction[] = [
            {
              label: "Detach",
              icon: Unlink,
              disabled: detach.isPending,
              onSelect: () => detach.mutate(row.volumeId ?? ""),
            },
          ]
          return actions
        }}
      />
    </div>
  )
}
