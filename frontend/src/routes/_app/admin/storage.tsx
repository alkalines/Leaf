import { useQuery } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { Link2, Plus, Scaling, Trash2, Unlink } from "lucide-react"
import { useMemo, useState } from "react"
import {
  attachVolume,
  createStoragePool,
  createStorageServer,
  createVolume,
  deleteStoragePool,
  deleteVolume,
  detachVolume,
  type OrphanView,
  type PoolView,
  removeOrphanedDisk,
  resizeVolume,
  type StorageServerView,
  type VolumeView,
} from "@/client"
import { AdminPageHeader, ErrorAlert } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { MountsSection } from "@/components/admin/mounts"
import { hasPermission } from "@/components/admin/permissions"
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
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
} from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"

export const Route = createFileRoute("/_app/admin/storage")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "storage list",
      "volume list",
      "mount list",
      "mount view",
    ])
  },
  component: StorageScreen,
})

type PoolDraft = {
  name: string
  kind: string
  path: string
}

const emptyPoolDraft: PoolDraft = { name: "", kind: "file", path: "" }

type ServerDraft = {
  name: string
  kind: string
  address: string
}

const emptyServerDraft: ServerDraft = { name: "", kind: "ssh", address: "" }

type VolumeDraft = {
  name: string
  pool: string
  size: string
  format: string
}

const emptyVolumeDraft: VolumeDraft = {
  name: "",
  pool: "",
  size: "10",
  format: "raw",
}

function StorageScreen() {
  const account = useSession().data
  const canStorage = account ? hasPermission(account, "storage list") : false
  const canVolumes = account
    ? hasPermission(account, "volume list") || canStorage
    : false
  const canMounts = account
    ? hasPermission(account, "mount list") ||
      hasPermission(account, "mount view")
    : false
  const invalidate = [
    ["storage", "pools"],
    ["storage", "servers"],
    ["storage", "volumes"],
    ["storage", "orphans"],
  ]

  const removePool = useAction(
    (id: string) => deleteStoragePool({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const removeVolume = useAction(
    (id: string) => deleteVolume({ path: { id }, throwOnError: true }),
    invalidate,
  )
  const attach = useAction(
    (input: { id: string; serverId: string }) =>
      attachVolume({
        path: { id: input.id },
        body: { server_id: input.serverId, hot_plug: false },
        throwOnError: true,
      }),
    invalidate,
  )
  const detach = useAction(
    (id: string) =>
      detachVolume({
        path: { id },
        body: { hot_unplug: false },
        throwOnError: true,
      }),
    invalidate,
  )
  const resize = useAction(
    (input: { id: string; sizeGb: number }) =>
      resizeVolume({
        path: { id: input.id },
        body: { size_gb: input.sizeGb },
        throwOnError: true,
      }),
    invalidate,
  )
  const removeOrphan = useAction(
    (id: string) =>
      removeOrphanedDisk({
        path: { id },
        query: { confirm: true },
        throwOnError: true,
      }),
    invalidate,
  )

  const [creatingPool, setCreatingPool] = useState(false)
  const [poolDraft, setPoolDraft] = useState<PoolDraft>(emptyPoolDraft)
  const [deletingPool, setDeletingPool] = useState<PoolView | null>(null)

  const createPool = useAction(async () => {
    await createStoragePool({
      body: {
        name: poolDraft.name,
        kind: poolDraft.kind,
        path: poolDraft.path,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [creatingServer, setCreatingServer] = useState(false)
  const [serverDraft, setServerDraft] = useState<ServerDraft>(emptyServerDraft)
  const createServer = useAction(async () => {
    await createStorageServer({
      body: {
        name: serverDraft.name,
        kind: serverDraft.kind,
        address: serverDraft.address,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [creatingVolume, setCreatingVolume] = useState(false)
  const [volumeDraft, setVolumeDraft] = useState<VolumeDraft>(emptyVolumeDraft)
  const createVolumeAction = useAction(async () => {
    await createVolume({
      body: {
        name: volumeDraft.name,
        pool_id: volumeDraft.pool,
        size_gb: Number(volumeDraft.size),
        format: volumeDraft.format,
      },
      throwOnError: true,
    })
  }, invalidate)

  const [attaching, setAttaching] = useState<VolumeView | null>(null)
  const [attachServer, setAttachServer] = useState("")
  const [resizing, setResizing] = useState<VolumeView | null>(null)
  const [resizeSize, setResizeSize] = useState("")
  const [deletingVolume, setDeletingVolume] = useState<VolumeView | null>(null)
  const [removingOrphan, setRemovingOrphan] = useState<OrphanView | null>(null)

  const poolOptions = useQuery({
    queryKey: ["storage", "pools", "options"],
    queryFn: () =>
      fetchPage<PoolView>("/api/v1/storage/pools", { page: 1, perPage: 100 }),
    enabled: creatingVolume,
  })
  const pools = poolOptions.data?.data ?? []

  const poolColumns = useMemo<ColumnDef<DataGridFeatures, PoolView>[]>(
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
        minSize: 140,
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
        id: "path",
        header: ({ column }) => (
          <DataGridColumnHeader title="Path" column={column} visibility />
        ),
        cell: ({ row }) => row.original.path,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "used",
        header: ({ column }) => (
          <DataGridColumnHeader title="Used" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.used_bytes == null ? "unknown" : row.original.used_bytes,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "total",
        header: ({ column }) => (
          <DataGridColumnHeader title="Total" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.total_bytes == null
            ? "unknown"
            : row.original.total_bytes,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const serverColumns = useMemo<
    ColumnDef<DataGridFeatures, StorageServerView>[]
  >(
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
        minSize: 140,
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
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => row.original.address,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "credentials",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Credentials"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => (row.original.has_credentials ? "stored" : "none"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const volumeColumns = useMemo<ColumnDef<DataGridFeatures, VolumeView>[]>(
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
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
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
        id: "size_gb",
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
      {
        id: "server",
        header: ({ column }) => (
          <DataGridColumnHeader title="Server" column={column} visibility />
        ),
        cell: ({ row }) => row.original.server_id ?? "—",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const orphanColumns = useMemo<ColumnDef<DataGridFeatures, OrphanView>[]>(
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
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "node",
        header: ({ column }) => (
          <DataGridColumnHeader title="Node" column={column} visibility />
        ),
        cell: ({ row }) => row.original.node_id,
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
        id: "size_gb",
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

  const failure =
    createPool.error ??
    removePool.error ??
    createServer.error ??
    createVolumeAction.error ??
    removeVolume.error ??
    attach.error ??
    detach.error ??
    resize.error ??
    removeOrphan.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Storage"
        description="Storage pools, servers, volumes, orphaned disks, and mounts."
      />
      <ErrorAlert error={failure} />

      {canStorage ? (
        <ResourceTable
          title="Storage pools"
          columns={poolColumns}
          getRowId={(pool) => pool.id}
          getRowLabel={(pool) => pool.name}
          queryKey={["storage", "pools"]}
          query={(request) =>
            fetchPage<PoolView>("/api/v1/storage/pools", request)
          }
          searchPlaceholder="Search pools…"
          filters={[
            { key: "name", label: "Name", type: "text" },
            { key: "kind", label: "Kind", type: "text" },
            { key: "path", label: "Path", type: "text" },
            { key: "used_bytes", label: "Used", type: "text" },
            { key: "total_bytes", label: "Total", type: "text" },
          ]}
          rowActions={(pool) => [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingPool(pool),
            },
          ]}
          actions={[
            {
              label: "Add pool",
              icon: Plus,
              onClick: () => {
                setPoolDraft(emptyPoolDraft)
                setCreatingPool(true)
              },
            },
          ]}
        />
      ) : null}

      {canStorage ? (
        <ResourceTable
          title="Storage servers"
          columns={serverColumns}
          getRowId={(server) => server.id}
          queryKey={["storage", "servers"]}
          query={(request) =>
            fetchPage<StorageServerView>("/api/v1/storage/servers", request)
          }
          searchPlaceholder="Search storage servers…"
          filters={[
            { key: "name", label: "Name", type: "text" },
            { key: "kind", label: "Kind", type: "text" },
            { key: "address", label: "Address", type: "text" },
            { key: "has_credentials", label: "Credentials", type: "text" },
          ]}
          showRowActions={false}
          actions={[
            {
              label: "Add storage server",
              icon: Plus,
              onClick: () => {
                setServerDraft(emptyServerDraft)
                setCreatingServer(true)
              },
            },
          ]}
        />
      ) : null}

      {canVolumes ? (
        <ResourceTable
          title="Volumes"
          columns={volumeColumns}
          getRowId={(volume) => volume.id}
          getRowLabel={(volume) => volume.name}
          queryKey={["storage", "volumes"]}
          query={(request) => fetchPage<VolumeView>("/api/v1/volumes", request)}
          searchPlaceholder="Search volumes…"
          filters={[
            { key: "name", label: "Name", type: "text" },
            { key: "pool_id", label: "Pool", type: "text" },
            { key: "size_gb", label: "Size GB", type: "text" },
            { key: "format", label: "Format", type: "text" },
            { key: "server_id", label: "Server", type: "text" },
          ]}
          rowActions={(volume) => {
            const actions: RowAction[] = []
            if (volume.server_id) {
              actions.push({
                label: "Detach",
                icon: Unlink,
                disabled: detach.isPending,
                onSelect: () => detach.mutate(volume.id),
              })
            } else {
              actions.push({
                label: "Attach",
                icon: Link2,
                disabled: attach.isPending,
                onSelect: () => {
                  setAttachServer("")
                  setAttaching(volume)
                },
              })
            }
            actions.push({
              label: "Resize",
              icon: Scaling,
              disabled: resize.isPending,
              onSelect: () => {
                setResizeSize("")
                setResizing(volume)
              },
            })
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              onSelect: () => setDeletingVolume(volume),
            })
            return actions
          }}
          actions={[
            {
              label: "Add volume",
              icon: Plus,
              onClick: () => {
                setVolumeDraft(emptyVolumeDraft)
                setCreatingVolume(true)
              },
            },
          ]}
        />
      ) : null}

      {canStorage ? (
        <ResourceTable
          title="Orphaned disks"
          columns={orphanColumns}
          getRowId={(orphan) => orphan.id}
          getRowLabel={(orphan) => orphan.name}
          queryKey={["storage", "orphans"]}
          query={(request) =>
            fetchPage<OrphanView>("/api/v1/storage/orphans", request)
          }
          searchPlaceholder="Search orphaned disks…"
          filters={[
            { key: "name", label: "Name", type: "text" },
            { key: "node_id", label: "Node", type: "text" },
            { key: "pool_id", label: "Pool", type: "text" },
            { key: "size_gb", label: "Size GB", type: "text" },
            { key: "format", label: "Format", type: "text" },
          ]}
          rowActions={(orphan) => [
            {
              label: "Remove",
              icon: Trash2,
              destructive: true,
              onSelect: () => setRemovingOrphan(orphan),
            },
          ]}
        />
      ) : null}

      {canMounts ? <MountsSection /> : null}

      <FormSheet
        open={creatingPool}
        onOpenChange={setCreatingPool}
        title="Add pool"
        description="Register a storage pool."
        submitLabel="Create pool"
        pending={createPool.isPending}
        error={createPool.error}
        onSubmit={() =>
          createPool.mutate(undefined, {
            onSuccess: () => {
              setCreatingPool(false)
              setPoolDraft(emptyPoolDraft)
            },
          })
        }
      >
        <Field
          id="pool-name"
          label="Name"
          value={poolDraft.name}
          onChange={(name) => setPoolDraft({ ...poolDraft, name })}
          required
        />
        <Field
          id="pool-kind"
          label="Kind"
          value={poolDraft.kind}
          onChange={(kind) => setPoolDraft({ ...poolDraft, kind })}
          required
        />
        <Field
          id="pool-path"
          label="Path"
          value={poolDraft.path}
          onChange={(path) => setPoolDraft({ ...poolDraft, path })}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingServer}
        onOpenChange={setCreatingServer}
        title="Add storage server"
        description="Register a remote storage server."
        submitLabel="Add storage server"
        pending={createServer.isPending}
        error={createServer.error}
        onSubmit={() =>
          createServer.mutate(undefined, {
            onSuccess: () => {
              setCreatingServer(false)
              setServerDraft(emptyServerDraft)
            },
          })
        }
      >
        <Field
          id="storage-server-name"
          label="Name"
          value={serverDraft.name}
          onChange={(name) => setServerDraft({ ...serverDraft, name })}
          required
        />
        <Field
          id="storage-server-kind"
          label="Kind"
          value={serverDraft.kind}
          onChange={(kind) => setServerDraft({ ...serverDraft, kind })}
          required
        />
        <Field
          id="storage-server-address"
          label="Address"
          value={serverDraft.address}
          onChange={(address) => setServerDraft({ ...serverDraft, address })}
          required
        />
      </FormSheet>

      <FormSheet
        open={creatingVolume}
        onOpenChange={setCreatingVolume}
        title="Add volume"
        description="Create a volume in a storage pool."
        submitLabel="Create volume"
        pending={createVolumeAction.isPending}
        error={createVolumeAction.error}
        onSubmit={() =>
          createVolumeAction.mutate(undefined, {
            onSuccess: () => {
              setCreatingVolume(false)
              setVolumeDraft(emptyVolumeDraft)
            },
          })
        }
      >
        <Field
          id="volume-name"
          label="Name"
          value={volumeDraft.name}
          onChange={(name) => setVolumeDraft({ ...volumeDraft, name })}
          required
        />
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="volume-pool"
            value={volumeDraft.pool}
            onChange={(pool) => setVolumeDraft({ ...volumeDraft, pool })}
          >
            <SelectOption value="">Pick a pool</SelectOption>
            {pools.map((pool) => (
              <SelectOption key={pool.id} value={pool.id}>
                {pool.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="volume-size"
          label="Size GB"
          type="number"
          value={volumeDraft.size}
          onChange={(size) => setVolumeDraft({ ...volumeDraft, size })}
          required
        />
        <Field
          id="volume-format"
          label="Format"
          value={volumeDraft.format}
          onChange={(format) => setVolumeDraft({ ...volumeDraft, format })}
          required
        />
      </FormSheet>

      <FormSheet
        open={attaching !== null}
        onOpenChange={(open) => {
          if (!open) {
            setAttaching(null)
          }
        }}
        title="Attach volume"
        description={
          attaching ? `Attach ${attaching.name} to a server.` : undefined
        }
        submitLabel="Attach"
        pending={attach.isPending}
        error={attach.error}
        onSubmit={() => {
          if (attaching && attachServer !== "") {
            attach.mutate(
              { id: attaching.id, serverId: attachServer },
              { onSuccess: () => setAttaching(null) },
            )
          }
        }}
      >
        <Field
          id="volume-attach-server"
          label="Server id"
          placeholder="Server id"
          value={attachServer}
          onChange={setAttachServer}
          required
        />
      </FormSheet>

      <FormSheet
        open={resizing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setResizing(null)
          }
        }}
        title="Resize volume"
        description={
          resizing ? `Change the size of ${resizing.name}.` : undefined
        }
        submitLabel="Resize"
        pending={resize.isPending}
        error={resize.error}
        onSubmit={() => {
          if (resizing && resizeSize !== "") {
            resize.mutate(
              { id: resizing.id, sizeGb: Number(resizeSize) },
              { onSuccess: () => setResizing(null) },
            )
          }
        }}
      >
        <Field
          id="volume-resize-size"
          label="New size (GB)"
          type="number"
          placeholder="GB"
          value={resizeSize}
          onChange={setResizeSize}
          required
        />
      </FormSheet>

      <AlertDialog
        open={deletingPool !== null}
        onOpenChange={(open) => !open && setDeletingPool(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete pool</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingPool?.name}? Volumes stored in it may become
              unreachable.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removePool.isPending}
              onClick={() => {
                if (deletingPool) {
                  removePool.mutate(deletingPool.id, {
                    onSuccess: () => setDeletingPool(null),
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingVolume !== null}
        onOpenChange={(open) => !open && setDeletingVolume(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete volume</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingVolume?.name}? This cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeVolume.isPending}
              onClick={() => {
                if (deletingVolume) {
                  removeVolume.mutate(deletingVolume.id, {
                    onSuccess: () => setDeletingVolume(null),
                  })
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={removingOrphan !== null}
        onOpenChange={(open) => !open && setRemovingOrphan(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove orphaned disk</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {removingOrphan?.name}? This cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeOrphan.isPending}
              onClick={() => {
                if (removingOrphan) {
                  removeOrphan.mutate(removingOrphan.id, {
                    onSuccess: () => setRemovingOrphan(null),
                  })
                }
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
