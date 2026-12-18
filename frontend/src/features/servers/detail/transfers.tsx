import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import type { ServerView } from "@/client"
import {
  cancelServerTransfer,
  getServerTransfer,
  listPlacement,
  startServerTransfer,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useList,
  useText,
} from "@/features/admin/kit"
import { errorMessage } from "@/features/sessions/hooks"
import { ApiError, keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

function splitList(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

/// Starting, inspecting, and cancelling a server transfer to another node.
export function TransfersTab({ server }: { server: ServerView }) {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const [targetNode, setTargetNode] = useState("")
  const [allocations, setAllocations] = useText()
  const [backups, setBackups] = useText()

  const nodes = useList(keys.placement, async () => {
    const { data } = await listPlacement({ throwOnError: true })

    return data?.data ?? []
  })
  const transfer = useQuery({
    queryKey: ["server", server.id, "transfer"],
    retry: false,
    queryFn: async () => {
      try {
        const { data } = await getServerTransfer({
          path: { id: server.id },
          throwOnError: true,
        })

        return data ?? null
      } catch (error) {
        const apiError = toApiError(error)
        if (apiError instanceof ApiError && apiError.status === 404) {
          return null
        }
        throw apiError
      }
    },
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", server.id, "transfer"],
    })
    void queryClient.invalidateQueries({ queryKey: keys.server(server.id) })
  }
  const start = useMutation({
    mutationFn: async () => {
      await startServerTransfer({
        path: { id: server.id },
        body: {
          target_node: targetNode,
          allocations: splitList(allocations),
          backups: splitList(backups),
        },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })
  const cancel = useMutation({
    mutationFn: async () => {
      await cancelServerTransfer({
        path: { id: server.id },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const current = transfer.data ?? null
  const failure = nodes.error ?? transfer.error ?? start.error ?? cancel.error

  return (
    <div className="flex flex-col gap-4">
      <Section title={t("servers.transfers.title")} error={failure}>
        <FormRow
          submit={t("servers.transfers.start")}
          pending={start.isPending}
          onSubmit={() => start.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <label
              htmlFor="transfer-target-node"
              className="text-sm font-medium"
            >
              {t("servers.transfers.targetNode")}
            </label>
            <SelectInput
              id="transfer-target-node"
              value={targetNode}
              onChange={setTargetNode}
              className="w-56"
            >
              <SelectOption value="">
                {t("servers.transfers.pickNode")}
              </SelectOption>
              {(nodes.data ?? []).map((node) => (
                <SelectOption key={node.id} value={node.id}>
                  {node.name}
                </SelectOption>
              ))}
            </SelectInput>
          </div>
          <Field
            id="transfer-allocations"
            label={t("servers.transfers.allocations")}
            value={allocations}
            onChange={setAllocations}
          />
          <Field
            id="transfer-backups"
            label={t("servers.transfers.backups")}
            value={backups}
            onChange={setBackups}
          />
        </FormRow>
      </Section>

      <Section title={t("servers.transfers.active")} error={transfer.error}>
        {current ? (
          <div className="flex flex-col gap-2 text-sm">
            <p>
              {t("servers.transfers.status", {
                status: current.status,
                source: current.source_node,
                target: current.target_node,
              })}
            </p>
            <p className="text-muted-foreground">
              {t("servers.transfers.allocationsLine", {
                value: current.allocations.join(", ") || t("common.none"),
              })}
            </p>
            <p className="text-muted-foreground">
              {t("servers.transfers.backupsLine", {
                value: current.backups.join(", ") || t("common.none"),
              })}
            </p>
            {current.error ? (
              <p role="alert" className="text-destructive">
                {errorMessage(current.error)}
              </p>
            ) : null}
            {!current.finished_at ? (
              <div>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={cancel.isPending}
                  onClick={() => cancel.mutate(undefined)}
                >
                  {t("servers.transfers.cancel")}
                </Button>
              </div>
            ) : null}
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("servers.transfers.none")}
          </p>
        )}
      </Section>
    </div>
  )
}
