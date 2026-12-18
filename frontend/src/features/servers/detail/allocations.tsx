import type { ServerView } from "@/client"
import {
  addServerAllocation,
  listServerAllocations,
  releaseServerAllocation,
  updateServerAllocation,
} from "@/client"
import { Button } from "@/components/ui/button"
import { DataTable, Section, useAction, useList } from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"

/// The network allocations bound to one server.
export function AllocationsTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const allocations = useList(
    ["server", server.id, "allocations"],
    async () => {
      const { data } = await listServerAllocations({
        path: { id: server.id },
        throwOnError: true,
      })

      return data ?? []
    },
  )
  const invalidate = [["server", server.id, "allocations"]]
  const add = useAction(
    () =>
      addServerAllocation({
        path: { id: server.id },
        throwOnError: true,
      }),
    invalidate,
  )
  const makePrimary = useAction(
    (allocation: string) =>
      updateServerAllocation({
        path: { id: server.id, allocation },
        body: { primary: true },
        throwOnError: true,
      }),
    invalidate,
  )
  const release = useAction(
    (allocation: string) =>
      releaseServerAllocation({
        path: { id: server.id, allocation },
        throwOnError: true,
      }),
    invalidate,
  )

  const held = allocations.data ?? []
  const limit =
    server.allocation_limit === 0
      ? "no allocations allowed"
      : `${held.length} of ${server.allocation_limit} used`

  return (
    <Section
      title="Allocations"
      description={`Addresses bound to this server (${limit}).`}
      error={
        allocations.error ?? add.error ?? makePrimary.error ?? release.error
      }
      actions={
        access.can("allocation.create") ? (
          <Button
            size="sm"
            disabled={add.isPending}
            onClick={() => add.mutate(undefined)}
          >
            Add allocation
          </Button>
        ) : null
      }
    >
      <DataTable
        rows={held}
        rowKey={(row) => row.id}
        empty="No allocations bound."
        columns={[
          {
            header: "Address",
            render: (row) => {
              const address =
                row.show_port === false ? row.ip : `${row.ip}:${row.port}`

              return row.alias ? `${row.alias} (${address})` : address
            },
          },
          {
            header: "",
            render: (row) => (
              <div className="flex flex-nowrap gap-2">
                {access.can("allocation.update") ? (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={makePrimary.isPending}
                    onClick={() => makePrimary.mutate(row.id)}
                  >
                    Make primary
                  </Button>
                ) : null}
                {access.can("allocation.delete") ? (
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={release.isPending}
                    onClick={() => release.mutate(row.id)}
                  >
                    Release
                  </Button>
                ) : null}
              </div>
            ),
          },
        ]}
      />
    </Section>
  )
}
