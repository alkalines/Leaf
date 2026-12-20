// server-paging: allowed — merges server volumes, disks, and mounts into one table
import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Unlink } from "lucide-react"
import { useMemo, useState } from "react"
import {
  attachServerMount,
  detachServerMount,
  detachVolume,
  listServerDisks,
  listServerMounts,
  listServerVolumes,
  type MountView,
  type ServerDiskView,
  type VolumeView,
} from "@/client"
import { hasPermission } from "@/components/admin/permissions"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert, LoadingText } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { clientPage, type Page, type PageRequest } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useServer } from "./server"

type StorageRow = {
  id: string
  name: string
  kind: "Volume" | "Disk" | "Mount"
  pool: string
  size_gb: number | null
  format: string
  volumeId?: string
  mountId?: string
}

type StorageScope = {
  volumes: boolean
  disks: boolean
  mounts: boolean
}

async function fetchStoragePage(
  serverId: string,
  scope: StorageScope,
  request: PageRequest,
): Promise<Page<StorageRow>> {
  try {
    const [volumes, disks, mounts] = await Promise.all([
      scope.volumes
        ? listServerVolumes({
            path: { id: serverId },
            throwOnError: true,
          }).then((response) => response.data?.data ?? [])
        : Promise.resolve<VolumeView[]>([]),
      scope.disks
        ? listServerDisks({ path: { id: serverId }, throwOnError: true }).then(
            (response) => response.data?.data ?? [],
          )
        : Promise.resolve<ServerDiskView[]>([]),
      scope.mounts
        ? listServerMounts({ path: { id: serverId }, throwOnError: true }).then(
            (response) => response.data?.data ?? [],
          )
        : Promise.resolve<MountView[]>([]),
    ])
    const rows: StorageRow[] = [
      ...volumes.map((volume) => ({
        id: `volume-${volume.id}`,
        name: volume.name,
        kind: "Volume" as const,
        pool: volume.pool_id,
        size_gb: volume.size_gb,
        format: volume.format,
        volumeId: volume.id,
      })),
      ...disks.map((disk) => ({
        id: `disk-${disk.name}`,
        name: disk.name,
        kind: "Disk" as const,
        pool: disk.pool_id,
        size_gb: disk.size_gb,
        format: disk.format,
      })),
      ...mounts.map((mount) => ({
        id: `mount-${mount.id}`,
        name: mount.name,
        kind: "Mount" as const,
        pool: `${mount.source} → ${mount.target}`,
        size_gb: null,
        format: mount.read_only ? "Read only" : "Read-write",
        mountId: mount.id,
      })),
    ]
    return clientPage(rows, request, (row) =>
      [row.name, row.kind, row.pool, row.format].join(" "),
    )
  } catch (error) {
    throw toApiError(error)
  }
}

/// The server Volumes & Disks page: attached volumes, disks, and mounts in one
/// table. Volumes and mounts are read when the caller has access to them, and
/// disks are requested only when the caller holds `storage view`.
export function StoragePage({ serverId }: { serverId: string }) {
  const server = useServer(serverId)
  const access = useServerAccess()
  const session = useSession()
  const queryClient = useQueryClient()
  const account = session.data
  const canViewDisks = account ? hasPermission(account, "storage view") : false
  const [attachingMount, setAttachingMount] = useState(false)
  const [mountId, setMountId] = useState("")
  const [detachingMount, setDetachingMount] = useState<StorageRow | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "storage"],
    })
  }

  const detach = useMutation({
    mutationFn: async (volumeId: string) => {
      await detachVolume({
        path: { id: volumeId },
        body: { hot_unplug: false },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const attachMount = useMutation({
    mutationFn: async () => {
      await attachServerMount({
        path: { id: serverId },
        body: { mount_id: mountId.trim() },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAttachingMount(false)
      setMountId("")
      invalidate()
    },
  })

  const detachMount = useMutation({
    mutationFn: async (id: string) => {
      await detachServerMount({
        path: { id: serverId, mount_id: id },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDetachingMount(null)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, StorageRow>[]>(
    () =>
      tableColumns<StorageRow>([
        {
          id: "name",
          accessorKey: "name",
          title: "Name",
          cell: (row) => <span className="font-medium">{row.name}</span>,
          primary: true,
          sorting: true,
          minSize: 160,
        },
        {
          id: "kind",
          title: "Kind",
          cell: (row) => row.kind,
        },
        {
          id: "pool",
          title: "Pool",
          cell: (row) => row.pool,
        },
        {
          id: "size",
          title: "Size GB",
          cell: (row) => row.size_gb ?? "—",
        },
        {
          id: "format",
          title: "Format",
          cell: (row) => row.format,
        },
      ]),
    [],
  )

  if (server.isError) {
    return <ErrorAlert error={server.error} />
  }

  if (!server.data) {
    return <LoadingText />
  }

  const scope: StorageScope = {
    volumes: access.fullAccess,
    disks: access.fullAccess && canViewDisks,
    mounts: access.can("mount.read"),
  }

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert
        error={detach.error ?? attachMount.error ?? detachMount.error}
      />
      <ResourceTable
        title="Volumes & Disks"
        description="Volumes, disks, and mounts attached to this server."
        columns={columns}
        getRowId={(row) => row.id}
        getRowLabel={(row) => row.name}
        queryKey={["server", serverId, "storage"]}
        query={(request) => fetchStoragePage(serverId, scope, request)}
        searchPlaceholder="Search volumes, disks, and mounts…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "kind", label: "Kind", type: "text" },
          { key: "pool", label: "Pool", type: "text" },
          { key: "size_gb", label: "Size GB", type: "number" },
          { key: "format", label: "Format", type: "text" },
        ]}
        actions={
          access.can("mount.update")
            ? [
                {
                  label: "Attach mount",
                  icon: Plus,
                  disabled: attachMount.isPending,
                  onClick: () => setAttachingMount(true),
                },
              ]
            : undefined
        }
        rowActions={(row) => {
          if (row.mountId) {
            if (!access.can("mount.update")) {
              return []
            }
            const actions: RowAction[] = [
              {
                label: "Detach",
                icon: Unlink,
                destructive: true,
                disabled: detachMount.isPending,
                onSelect: () => setDetachingMount(row),
              },
            ]
            return actions
          }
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

      <FormSheet
        open={attachingMount}
        onOpenChange={setAttachingMount}
        title="Attach mount"
        description="Attach a user-mountable mount to this server."
        submitLabel="Attach mount"
        pending={attachMount.isPending}
        error={attachMount.error}
        onSubmit={() => attachMount.mutate()}
      >
        <Field
          id="server-mount-id"
          label="Mount id"
          value={mountId}
          onChange={setMountId}
          required
        />
      </FormSheet>

      <ConfirmDialog
        open={detachingMount !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDetachingMount(null)
          }
        }}
        title="Detach mount"
        description={<>Detach {detachingMount?.name} from this server?</>}
        confirmLabel="Detach"
        pending={detachMount.isPending}
        onConfirm={() => {
          if (detachingMount?.mountId) {
            detachMount.mutate(detachingMount.mountId)
          }
        }}
      />
    </div>
  )
}
