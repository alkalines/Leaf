import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Check, Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  type AllocationView,
  addServerAllocation,
  releaseServerAllocation,
  updateServerAllocation,
} from "@/client"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"
import { allocationAddressLabel } from "@/lib/allocation"
import { useServer } from "./server"

/// The network allocations bound to one server.
export function AllocationsSection({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const server = useServer(serverId)
  const [releasing, setReleasing] = useState<AllocationView | null>(null)
  const [editing, setEditing] = useState<AllocationView | null>(null)
  const [alias, setAlias] = useState("")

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

  const updateAlias = useMutation({
    mutationFn: async (allocation: string) => {
      await updateServerAllocation({
        path: { id: serverId, allocation },
        body: { alias: alias.trim() },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditing(null)
      invalidate()
    },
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
    () =>
      tableColumns<AllocationView>([
        {
          id: "address",
          title: "Address",
          cell: (row) => (
            <span className="font-medium">{allocationAddressLabel(row)}</span>
          ),
          primary: true,
          minSize: 160,
        },
        {
          id: "ip",
          title: "IP",
          cell: (row) => row.ip,
        },
        {
          id: "port",
          title: "Port",
          cell: (row) => row.port,
        },
      ]),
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
      <ErrorAlert
        error={
          add.error ?? updateAlias.error ?? makePrimary.error ?? release.error
        }
      />
      <ResourceTable
        title="Allocations"
        description={description}
        columns={columns}
        getRowId={(allocation) => allocation.id}
        getRowLabel={allocationAddressLabel}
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
              label: "Edit alias",
              icon: Pencil,
              disabled: updateAlias.isPending,
              onSelect: () => {
                setAlias(allocation.alias ?? "")
                setEditing(allocation)
              },
            })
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

      <FormSheet
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setEditing(null)
          }
        }}
        title="Edit allocation alias"
        description="Show a hostname instead of the bound address on the server pages."
        submitLabel="Save alias"
        pending={updateAlias.isPending}
        error={updateAlias.error}
        onSubmit={() => {
          if (editing) {
            updateAlias.mutate(editing.id)
          }
        }}
      >
        <Field
          id="allocation-alias"
          label="Alias"
          value={alias}
          onChange={setAlias}
        />
      </FormSheet>

      <ConfirmDialog
        open={releasing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setReleasing(null)
          }
        }}
        title="Release allocation"
        description={
          <>
            Release{" "}
            {releasing ? allocationAddressLabel(releasing) : "this allocation"}{" "}
            from this server?
          </>
        }
        confirmLabel="Release"
        pending={release.isPending}
        onConfirm={() => {
          if (releasing) {
            release.mutate(releasing.id)
          }
        }}
      />
    </div>
  )
}
