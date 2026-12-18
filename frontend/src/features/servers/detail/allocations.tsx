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
import { useTranslation } from "@/lib/i18n"

/// The network allocations bound to one server.
export function AllocationsTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const allocations = useList(
    ["server", server.id, "allocations"],
    async () => {
      const { data } = await listServerAllocations({
        path: { id: server.id },
        throwOnError: true,
      })

      return data?.data ?? []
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
      ? t("servers.allocations.noAllowed")
      : t("servers.allocations.used", {
          used: held.length,
          limit: server.allocation_limit,
        })

  return (
    <Section
      title={t("servers.allocations.title")}
      description={t("servers.allocations.description", { limit })}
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
            {t("servers.allocations.add")}
          </Button>
        ) : null
      }
    >
      <DataTable
        rows={held}
        rowKey={(row) => row.id}
        empty={t("servers.allocations.empty")}
        columns={[
          {
            header: t("common.address"),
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
                    {t("servers.allocations.makePrimary")}
                  </Button>
                ) : null}
                {access.can("allocation.delete") ? (
                  <Button
                    variant="destructive"
                    size="sm"
                    disabled={release.isPending}
                    onClick={() => release.mutate(row.id)}
                  >
                    {t("servers.allocations.release")}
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
