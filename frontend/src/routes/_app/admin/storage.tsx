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
import { Badge } from "@/components/ui/badge"
import { FormSheet } from "@/features/admin/form-sheet"
import {
  Field,
  SelectInput,
  SelectOption,
  useAction,
} from "@/features/admin/kit"
import {
  fetchAllPages,
  fetchPage,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"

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

type StorageKind = "Pool" | "Storage server" | "Volume" | "Orphaned disk"

/// One row of the unified Storages table. Exactly one source view is set, and
/// the row's kind decides which actions the table offers.
type StorageRow = {
  id: string
  name: string
  kind: StorageKind
  location: string
  size: string
  format: string
  pool?: PoolView
  volume?: VolumeView
  orphan?: OrphanView
}

type StorageScope = {
  storage: boolean
  volumes: boolean
}

function formatBytes(bytes: number | null | undefined): string {
  return bytes == null ? "unknown" : `${bytes} bytes`
}

/// Read the storage resources the caller may see and return them as one
/// client-paged table. Each source endpoint keeps its own permission check.
async function fetchStoragesPage(
  scope: StorageScope,
  request: PageRequest,
): Promise<Page<StorageRow>> {
  try {
    const [pools, servers, volumes, orphans] = await Promise.all([
      scope.storage
        ? fetchAllPages<PoolView>("/api/v1/storage/pools", { perPage: 100 })
        : Promise.resolve<PoolView[]>([]),
      scope.storage
        ? fetchAllPages<StorageServerView>("/api/v1/storage/servers", {
            perPage: 100,
          })
        : Promise.resolve<StorageServerView[]>([]),
      scope.volumes
        ? fetchAllPages<VolumeView>("/api/v1/volumes", { perPage: 100 })
        : Promise.resolve<VolumeView[]>([]),
      scope.storage
        ? fetchAllPages<OrphanView>("/api/v1/storage/orphans", {
            perPage: 100,
          })
        : Promise.resolve<OrphanView[]>([]),
    ])
    const rows: StorageRow[] = [
      ...pools.map((pool) => ({
        id: `pool-${pool.id}`,
        name: pool.name,
        kind: "Pool" as const,
        location: pool.path,
        size: `${formatBytes(pool.used_bytes)} / ${formatBytes(pool.total_bytes)}`,
        format: pool.kind,
        pool,
      })),
      ...servers.map((server) => ({
        id: `storage-server-${server.id}`,
        name: server.name,
        kind: "Storage server" as const,
        location: server.address,
        size: "—",
        format: server.kind,
      })),
      ...volumes.map((volume) => ({
        id: `volume-${volume.id}`,
        name: volume.name,
        kind: "Volume" as const,
        location: volume.pool_id,
        size: `${volume.size_gb} GB`,
        format: volume.format,
        volume,
      })),
      ...orphans.map((orphan) => ({
        id: `orphan-${orphan.id}`,
        name: orphan.name,
        kind: "Orphaned disk" as const,
        location: `${orphan.node_id} / ${orphan.pool_id}`,
        size: `${orphan.size_gb} GB`,
        format: orphan.format,
        orphan,
      })),
    ]
    const filtered = filterItems(rows, request.filter)
    const term = request.search?.trim().toLowerCase() ?? ""
    const matching =
      term === ""
        ? filtered
        : filtered.filter((row) =>
            [row.name, row.kind, row.location, row.size, row.format].some(
              (value) => value.toLowerCase().includes(term),
            ),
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
  } catch (error) {
    throw toApiError(error)
  }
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
  const scope: StorageScope = { storage: canStorage, volumes: canVolumes }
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
        minSize: 140,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Type" column={column} visibility />
        ),
        cell: ({ row }) => <Badge variant="outline">{row.original.kind}</Badge>,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "location",
        header: ({ column }) => (
          <DataGridColumnHeader title="Location" column={column} visibility />
        ),
        cell: ({ row }) => row.original.location,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "size",
        header: ({ column }) => (
          <DataGridColumnHeader title="Size" column={column} visibility />
        ),
        cell: ({ row }) => row.original.size,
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

  const storageActions = (row: StorageRow): RowAction[] => {
    if (row.pool) {
      const pool = row.pool

      return [
        {
          label: "Delete",
          icon: Trash2,
          destructive: true,
          onSelect: () => setDeletingPool(pool),
        },
      ]
    }

    if (row.orphan) {
      const orphan = row.orphan

      return [
        {
          label: "Remove",
          icon: Trash2,
          destructive: true,
          onSelect: () => setRemovingOrphan(orphan),
        },
      ]
    }

    const volume = row.volume
    if (!volume) {
      return []
    }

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
  }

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

  const headerActions = [
    ...(canStorage
      ? [
          {
            label: "Add pool",
            icon: Plus,
            onClick: () => {
              setPoolDraft(emptyPoolDraft)
              setCreatingPool(true)
            },
          },
          {
            label: "Add storage server",
            icon: Plus,
            onClick: () => {
              setServerDraft(emptyServerDraft)
              setCreatingServer(true)
            },
          },
        ]
      : []),
    ...(canVolumes
      ? [
          {
            label: "Add volume",
            icon: Plus,
            onClick: () => {
              setVolumeDraft(emptyVolumeDraft)
              setCreatingVolume(true)
            },
          },
        ]
      : []),
  ]

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Storage"
        description="Storage pools, servers, volumes, orphaned disks, and mounts."
      />
      <ErrorAlert error={failure} />

      {canStorage || canVolumes ? (
        <ResourceTable
          title="Storages"
          description="Storage pools, storage servers, volumes, and orphaned disks."
          columns={columns}
          getRowId={(row) => row.id}
          getRowLabel={(row) => row.name}
          queryKey={["storage", "storages", scope.storage, scope.volumes]}
          query={(request) => fetchStoragesPage(scope, request)}
          searchPlaceholder="Search storage…"
          filters={[
            { key: "name", label: "Name", type: "text" },
            {
              key: "kind",
              label: "Type",
              type: "select",
              options: [
                { value: "Pool", label: "Pool" },
                { value: "Storage server", label: "Storage server" },
                { value: "Volume", label: "Volume" },
                { value: "Orphaned disk", label: "Orphaned disk" },
              ],
            },
            { key: "location", label: "Location", type: "text" },
            { key: "format", label: "Format", type: "text" },
          ]}
          rowActions={storageActions}
          actions={headerActions}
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
