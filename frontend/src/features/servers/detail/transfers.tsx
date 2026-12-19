import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Shield } from "lucide-react"
import { useState } from "react"
import {
  cancelServerTransfer,
  getServerTransfer,
  startServerTransfer,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { hasAnyPermission } from "@/components/admin/permissions"
import {
  EmptyState,
  PageHeader,
  SettingsGroup,
  SettingsRow,
  Surface,
} from "@/components/interface/primitives"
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
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import { fetchAllPages } from "@/features/admin/query"
import { useSession } from "@/features/sessions/hooks"
import { ApiError, keys, toApiError } from "@/lib/api"

function splitList(value: string): string[] {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter((item) => item !== "")
}

/// Starting, inspecting, and cancelling a server transfer to another node.
export function TransfersPage({ serverId }: { serverId: string }) {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const allowed = account
    ? hasAnyPermission(account, [
        "server update",
        "server delete",
        "server power",
      ])
    : false
  const [starting, setStarting] = useState(false)
  const [targetNode, setTargetNode] = useState("")
  const [allocations, setAllocations] = useState("")
  const [backups, setBackups] = useState("")
  const [cancelling, setCancelling] = useState(false)

  const nodes = useQuery({
    queryKey: keys.placement,
    enabled: allowed,
    queryFn: async () => {
      try {
        return await fetchAllPages<{
          id: string
          name: string
        }>("/api/v1/nodes/placement", { perPage: 200 })
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const transfer = useQuery({
    queryKey: ["server", serverId, "transfer"],
    enabled: allowed,
    retry: false,
    queryFn: async () => {
      try {
        const { data } = await getServerTransfer({
          path: { id: serverId },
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
      queryKey: ["server", serverId, "transfer"],
    })
    void queryClient.invalidateQueries({ queryKey: keys.server(serverId) })
  }

  const start = useMutation({
    mutationFn: async () => {
      await startServerTransfer({
        path: { id: serverId },
        body: {
          target_node: targetNode,
          allocations: splitList(allocations),
          backups: splitList(backups),
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setStarting(false)
      setTargetNode("")
      setAllocations("")
      setBackups("")
      invalidate()
    },
  })

  const cancel = useMutation({
    mutationFn: async () => {
      await cancelServerTransfer({
        path: { id: serverId },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCancelling(false)
      invalidate()
    },
  })

  if (session.isPending) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Transfers"
          description="Move this server to another node."
        />
      </div>
    )
  }

  if (!allowed) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Transfers"
          description="Move this server to another node."
        />
        <EmptyState
          icon={Shield}
          title="Administrator access required"
          description="Only administrators can transfer servers between nodes."
        />
      </div>
    )
  }

  const current = transfer.data ?? null

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Transfers"
        description="Move this server to another node."
        actions={
          <Button size="sm" onClick={() => setStarting(true)}>
            Start transfer
          </Button>
        }
      />
      <ErrorAlert
        error={nodes.error ?? transfer.error ?? start.error ?? cancel.error}
      />
      {current ? (
        <SettingsGroup
          title="Active transfer"
          description={`Status: ${current.status} from ${current.source_node} to ${current.target_node}`}
        >
          <SettingsRow title="Allocations">
            <span className="text-sm">
              {current.allocations.join(", ") || "None"}
            </span>
          </SettingsRow>
          <SettingsRow title="Backups">
            <span className="text-sm">
              {current.backups.join(", ") || "None"}
            </span>
          </SettingsRow>
          {current.error ? (
            <SettingsRow title="Error">
              <span role="alert" className="text-sm text-destructive">
                {current.error}
              </span>
            </SettingsRow>
          ) : null}
          {!current.finished_at ? (
            <SettingsRow title="Cancel transfer">
              <Button
                variant="destructive"
                size="sm"
                disabled={cancel.isPending}
                onClick={() => setCancelling(true)}
              >
                Cancel transfer
              </Button>
            </SettingsRow>
          ) : null}
        </SettingsGroup>
      ) : (
        <Surface className="p-4">
          <p className="text-sm text-muted-foreground">No active transfer.</p>
        </Surface>
      )}

      <FormSheet
        open={starting}
        onOpenChange={setStarting}
        title="Start transfer"
        description="Move this server to another node."
        submitLabel="Start transfer"
        pending={start.isPending}
        error={start.error}
        onSubmit={() => start.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="transfer-target-node">Target node</Label>
          <SelectInput
            id="transfer-target-node"
            value={targetNode}
            onChange={setTargetNode}
          >
            <SelectOption value="">Pick a node</SelectOption>
            {(nodes.data ?? []).map((node) => (
              <SelectOption key={node.id} value={node.id}>
                {node.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="transfer-allocations"
          label="Target allocation ids (comma-separated)"
          value={allocations}
          onChange={setAllocations}
        />
        <Field
          id="transfer-backups"
          label="Backup ids to move (comma-separated)"
          value={backups}
          onChange={setBackups}
        />
      </FormSheet>

      <AlertDialog open={cancelling} onOpenChange={setCancelling}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Cancel transfer</AlertDialogTitle>
            <AlertDialogDescription>
              Cancel the active transfer for this server?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={cancel.isPending}
              onClick={() => cancel.mutate()}
            >
              Cancel transfer
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
