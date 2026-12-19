import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Unlink } from "lucide-react"
import { useMemo, useState } from "react"
import { attachServerMount, detachServerMount, type MountView } from "@/client"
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
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"

/// Mounts attached to one server.
export function MountsPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [attaching, setAttaching] = useState(false)
  const [mountId, setMountId] = useState("")
  const [detaching, setDetaching] = useState<MountView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "mounts"],
    })
  }

  const attach = useMutation({
    mutationFn: async () => {
      await attachServerMount({
        path: { id: serverId },
        body: { mount_id: mountId.trim() },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAttaching(false)
      setMountId("")
      invalidate()
    },
  })

  const detach = useMutation({
    mutationFn: async (mount: string) => {
      await detachServerMount({
        path: { id: serverId, mount_id: mount },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDetaching(null)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, MountView>[]>(
    () => [
      {
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "paths",
        header: ({ column }) => (
          <DataGridColumnHeader title="Paths" column={column} visibility />
        ),
        cell: ({ row }) => `${row.original.source} → ${row.original.target}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "flags",
        header: ({ column }) => (
          <DataGridColumnHeader title="Flags" column={column} visibility />
        ),
        cell: ({ row }) =>
          row.original.read_only ? "Read only" : "Read-write",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Mounts"
        description="Mounts attached to this server."
      />
      <ErrorAlert error={attach.error ?? detach.error} />
      <ResourceTable
        title="Mounts"
        description="Shared storage attached to this server."
        columns={columns}
        getRowId={(mount) => mount.id}
        getRowLabel={(mount) => mount.name}
        queryKey={["server", serverId, "mounts"]}
        query={(request) =>
          fetchPage<MountView>(`/api/v1/servers/${serverId}/mounts`, request)
        }
        searchPlaceholder="Search mounts…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "target", label: "Target", type: "text" },
          { key: "source", label: "Source", type: "text" },
          { key: "read_only", label: "Read only", type: "boolean" },
        ]}
        empty="No mounts attached."
        actions={
          access.can("mount.update")
            ? [
                {
                  label: "Attach mount",
                  icon: Plus,
                  disabled: attach.isPending,
                  onClick: () => setAttaching(true),
                },
              ]
            : undefined
        }
        rowActions={(mount) => {
          if (!access.can("mount.update")) {
            return []
          }
          const actions: RowAction[] = [
            {
              label: "Detach",
              icon: Unlink,
              destructive: true,
              disabled: detach.isPending,
              onSelect: () => setDetaching(mount),
            },
          ]
          return actions
        }}
      />

      <FormSheet
        open={attaching}
        onOpenChange={setAttaching}
        title="Attach mount"
        description="Attach a user-mountable mount to this server."
        submitLabel="Attach mount"
        pending={attach.isPending}
        error={attach.error}
        onSubmit={() => attach.mutate()}
      >
        <Field
          id="server-mount-id"
          label="Mount id"
          value={mountId}
          onChange={setMountId}
          required
        />
      </FormSheet>

      <AlertDialog
        open={detaching !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDetaching(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Detach mount</AlertDialogTitle>
            <AlertDialogDescription>
              Detach {detaching?.name} from this server?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={detach.isPending}
              onClick={() => {
                if (detaching) {
                  detach.mutate(detaching.id)
                }
              }}
            >
              Detach
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
