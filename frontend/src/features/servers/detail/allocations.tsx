import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Check, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type AllocationView,
  addServerAllocation,
  releaseServerAllocation,
  updateServerAllocation,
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
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"
import { useServer } from "./server"

function addressLabel(allocation: AllocationView): string {
  const address =
    allocation.show_port === false
      ? allocation.ip
      : `${allocation.ip}:${allocation.port}`

  return allocation.alias ? `${allocation.alias} (${address})` : address
}

/// The network allocations bound to one server.
export function AllocationsPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const server = useServer(serverId)
  const [releasing, setReleasing] = useState<AllocationView | null>(null)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "allocations"],
    })
  }

  const add = useMutation({
    mutationFn: async () => {
      await addServerAllocation({
        path: { id: serverId },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const makePrimary = useMutation({
    mutationFn: async (allocation: string) => {
      await updateServerAllocation({
        path: { id: serverId, allocation },
        body: { primary: true },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const release = useMutation({
    mutationFn: async (allocation: string) => {
      await releaseServerAllocation({
        path: { id: serverId, allocation },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setReleasing(null)
      invalidate()
    },
  })

  const columns = useMemo<ColumnDef<DataGridFeatures, AllocationView>[]>(
    () => [
      {
        id: "address",
        header: ({ column }) => (
          <DataGridColumnHeader title="Address" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{addressLabel(row.original)}</span>
        ),
        minSize: 160,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "ip",
        header: ({ column }) => (
          <DataGridColumnHeader title="IP" column={column} visibility />
        ),
        cell: ({ row }) => row.original.ip,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "port",
        header: ({ column }) => (
          <DataGridColumnHeader title="Port" column={column} visibility />
        ),
        cell: ({ row }) => row.original.port,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const limit = server.data?.allocation_limit ?? 0
  const description = server.data
    ? limit === 0
      ? "No allocations allowed."
      : `Addresses bound to this server (${limit} allowed).`
    : "Addresses bound to this server."

  return (
    <div className="flex flex-col gap-4">
      <PageHeader title="Allocations" description={description} />
      <ErrorAlert error={add.error ?? makePrimary.error ?? release.error} />
      <ResourceTable
        title="Allocations"
        description={description}
        columns={columns}
        getRowId={(allocation) => allocation.id}
        getRowLabel={addressLabel}
        queryKey={["server", serverId, "allocations"]}
        query={(request) =>
          fetchPage<AllocationView>(
            `/api/v1/servers/${serverId}/allocations`,
            request,
          )
        }
        searchPlaceholder="Search allocations…"
        filters={[
          { key: "address", label: "Address", type: "text" },
          { key: "ip", label: "IP", type: "text" },
          { key: "port", label: "Port", type: "number" },
          { key: "alias", label: "Alias", type: "text" },
          { key: "show_port", label: "Show port", type: "boolean" },
        ]}
        empty="No allocations bound."
        actions={
          access.can("allocation.create")
            ? [
                {
                  label: "Add allocation",
                  icon: Plus,
                  disabled: add.isPending,
                  onClick: () => add.mutate(),
                },
              ]
            : undefined
        }
        rowActions={(allocation) => {
          const actions: RowAction[] = []
          if (access.can("allocation.update")) {
            actions.push({
              label: "Make primary",
              icon: Check,
              disabled: makePrimary.isPending,
              onSelect: () => makePrimary.mutate(allocation.id),
            })
          }
          if (access.can("allocation.delete")) {
            actions.push({
              label: "Release",
              icon: Trash2,
              destructive: true,
              disabled: release.isPending,
              onSelect: () => setReleasing(allocation),
            })
          }
          return actions
        }}
      />

      <AlertDialog
        open={releasing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setReleasing(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Release allocation</AlertDialogTitle>
            <AlertDialogDescription>
              Release {releasing ? addressLabel(releasing) : "this allocation"}{" "}
              from this server?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={release.isPending}
              onClick={() => {
                if (releasing) {
                  release.mutate(releasing.id)
                }
              }}
            >
              Release
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
