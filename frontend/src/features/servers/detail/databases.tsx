import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, RefreshCw, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createServerDatabase,
  deleteServerDatabase,
  rotateServerDatabasePassword,
  type ServerDatabaseView,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { PageHeader, Surface } from "@/components/interface/primitives"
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

/// Databases provisioned for one server on its database hosts.
export function DatabasesPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [creating, setCreating] = useState(false)
  const [name, setName] = useState("")
  const [remote, setRemote] = useState("%")
  const [maxConnections, setMaxConnections] = useState("")
  const [host, setHost] = useState("")
  const [revealed, setRevealed] = useState("")
  const [deleting, setDeleting] = useState<ServerDatabaseView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "databases"],
    })
  }

  const resetForm = () => {
    setName("")
    setRemote("%")
    setMaxConnections("")
    setHost("")
  }

  const create = useMutation({
    mutationFn: async () => {
      await createServerDatabase({
        path: { id: serverId },
        body: {
          name: name.trim() === "" ? null : name.trim(),
          remote,
          max_connections:
            maxConnections.trim() === "" ? null : Number(maxConnections),
          host: host.trim() === "" ? null : host.trim(),
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      resetForm()
      invalidate()
    },
  })

  const remove = useMutation({
    mutationFn: async (databaseId: string) => {
      await deleteServerDatabase({
        path: { id: serverId, database_id: databaseId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeleting(null)
      invalidate()
    },
  })

  const rotate = useMutation({
    mutationFn: async (databaseId: string) => {
      const { data } = await rotateServerDatabasePassword({
        path: { id: serverId, database_id: databaseId },
        throwOnError: true,
      })

      return data?.password ?? ""
    },
    onSuccess: (password) => {
      setRevealed(password)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, ServerDatabaseView>[]>(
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
        id: "username",
        header: ({ column }) => (
          <DataGridColumnHeader title="Username" column={column} visibility />
        ),
        cell: ({ row }) => row.original.username,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "remote",
        header: ({ column }) => (
          <DataGridColumnHeader title="Remote" column={column} visibility />
        ),
        cell: ({ row }) => row.original.remote,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "host_id",
        header: ({ column }) => (
          <DataGridColumnHeader title="Host" column={column} visibility />
        ),
        cell: ({ row }) => row.original.host_id,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "password",
        header: ({ column }) => (
          <DataGridColumnHeader title="Password" column={column} visibility />
        ),
        cell: ({ row }) => row.original.password ?? "hidden",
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
        title="Databases"
        description="Databases provisioned for this server on its database hosts."
      />
      <ErrorAlert error={create.error ?? remove.error ?? rotate.error} />
      <ResourceTable
        title="Databases"
        description="Databases provisioned for this server."
        columns={columns}
        getRowId={(database) => database.id}
        getRowLabel={(database) => database.name}
        queryKey={["server", serverId, "databases"]}
        query={(request) =>
          fetchPage<ServerDatabaseView>(
            `/api/v1/servers/${serverId}/databases`,
            request,
          )
        }
        searchPlaceholder="Search databases…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "username", label: "Username", type: "text" },
          { key: "remote", label: "Remote", type: "text" },
          { key: "host_id", label: "Host", type: "text" },
        ]}
        empty="No databases yet."
        actions={
          access.can("database.create")
            ? [
                {
                  label: "Create database",
                  icon: Plus,
                  disabled: create.isPending,
                  onClick: () => setCreating(true),
                },
              ]
            : undefined
        }
        rowActions={(database) => {
          const actions: RowAction[] = []
          if (access.can("database.update")) {
            actions.push({
              label: "Rotate password",
              icon: RefreshCw,
              disabled: rotate.isPending,
              onSelect: () => rotate.mutate(database.id),
            })
          }
          if (access.can("database.delete")) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeleting(database),
            })
          }
          return actions
        }}
      />

      {revealed ? (
        <Surface className="p-3">
          <p role="status" className="text-sm break-all text-muted-foreground">
            New password: {revealed}
          </p>
        </Surface>
      ) : null}

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create database"
        description="Provision a database for this server."
        submitLabel="Create database"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
      >
        <Field
          id="database-name"
          label="Name (optional)"
          value={name}
          onChange={setName}
        />
        <Field
          id="database-remote"
          label="Remote access"
          value={remote}
          onChange={setRemote}
          required
        />
        <Field
          id="database-max-connections"
          label="Max connections (optional)"
          type="number"
          value={maxConnections}
          onChange={setMaxConnections}
        />
        <Field
          id="database-host"
          label="Host id (optional)"
          value={host}
          onChange={setHost}
        />
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete database</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deleting?.name}? This action cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate(deleting.id)
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
