import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Trash2, TriangleAlert } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { removeServer, type ServerView } from "@/client"
import { client } from "@/client/client.gen"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { StatusBadge, serverStatusTone } from "@/components/ui/badge"
import { tableColumns } from "@/features/admin/columns"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"

const serverId = (server: ServerView) => server.id

const columns: ColumnDef<DataGridFeatures, ServerView>[] =
  tableColumns<ServerView>([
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
      id: "owner",
      title: "Owner",
      cell: (row) => (
        <div className="flex flex-col">
          <span>{row.owner_id}</span>
          <span className="text-xs text-muted-foreground">
            {row.owner_type}
          </span>
        </div>
      ),
    },
    {
      id: "organization",
      title: "Organization",
      cell: (row) => row.organization_id ?? "—",
    },
    {
      id: "node",
      title: "Node",
      cell: (row) => row.node_id,
    },
    {
      id: "state",
      title: "State",
      cell: (row) => (
        <StatusBadge tone={serverStatusTone(row.status)}>
          {row.status}
        </StatusBadge>
      ),
    },
  ])

export function AdminServersScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canDelete = account ? hasPermission(account, "server delete") : false
  const [removing, setRemoving] = useState<ServerView | null>(null)
  const [forcing, setForcing] = useState<ServerView | null>(null)

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeServer({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setRemoving(null)
      toast.success("Server removed.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.servers })
    },
  })

  const force = useMutation({
    mutationFn: async (id: string) => {
      const { data } = await client.delete<
        { 202: ServerView & { node_error?: string | null } },
        unknown,
        true
      >({
        url: "/api/v1/servers/{id}",
        path: { id },
        query: { force: true },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      setForcing(null)
      const nodeError = data.node_error?.trim()
      if (nodeError) {
        toast.warning(`Server deleted with a node error: ${nodeError}`)
      } else {
        toast.success("Server force deleted.")
      }
      void queryClient.invalidateQueries({ queryKey: adminKeys.servers })
    },
  })

  const failure = remove.error ?? force.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="VMs"
        description="Virtual machines across owners and organizations."
      />
      <ErrorAlert error={failure} />

      <ResourceTable
        title="VM inventory"
        description="Filter by owner or organization."
        columns={columns}
        getRowId={serverId}
        getRowLabel={(server) => server.name}
        queryKey={adminKeys.servers}
        query={(request) =>
          fetchPage<ServerView>("/api/v1/admin/servers", request)
        }
        searchPlaceholder="Search VMs…"
        filters={[
          {
            key: "owner_id",
            label: "Owner",
            type: "text",
            operators: ["eq"],
          },
          {
            key: "organization_id",
            label: "Organization",
            type: "text",
            operators: ["eq"],
          },
          { key: "state", label: "State", type: "text", operators: ["eq"] },
          { key: "kind", label: "Kind", type: "text", operators: ["eq"] },
        ]}
        showRowActions={canDelete}
        rowActions={(server) => {
          const actions: RowAction[] = [
            {
              label: "Remove",
              icon: Trash2,
              destructive: true,
              onSelect: () => setRemoving(server),
            },
            {
              label: "Force delete",
              icon: TriangleAlert,
              destructive: true,
              onSelect: () => setForcing(server),
            },
          ]

          return actions
        }}
        refetchInterval={(page) =>
          (page?.data ?? []).some((server) => server.status === "deleting")
            ? 2_000
            : false
        }
      />

      <ConfirmDialog
        open={removing !== null}
        onOpenChange={(open) => !open && setRemoving(null)}
        title="Remove server"
        description={
          <>Remove {removing?.name}? The server is deleted from its node.</>
        }
        confirmLabel="Remove"
        pending={remove.isPending}
        onConfirm={() => {
          if (removing) remove.mutate(removing.id)
        }}
      />

      <ConfirmDialog
        open={forcing !== null}
        onOpenChange={(open) => !open && setForcing(null)}
        title="Force delete server"
        description={
          <>
            Force delete {forcing?.name}? The panel drops the record even when
            the node cannot be reached.
          </>
        }
        confirmLabel="Force delete"
        pending={force.isPending}
        onConfirm={() => {
          if (forcing) force.mutate(forcing.id)
        }}
      />
    </div>
  )
}
