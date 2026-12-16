import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import {
  listNodes,
  type NodeView,
  registerNode,
  removeNode,
  updateNode,
} from "@/client"
import { Badge, nodeStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { formatAge } from "@/lib/time"
import { AdminPageHeader, ErrorAlert, StatusMessage } from "./common"
import { hasPermission } from "./permissions"

type NodeDraft = {
  name: string
  hostname: string
  port: string
  location: string
}

function draftFromNode(node: NodeView): NodeDraft {
  return {
    name: node.name,
    hostname: node.hostname,
    port: String(node.port),
    location: node.location,
  }
}

export function AdminNodesScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canCreate = account ? hasPermission(account, "node create") : false
  const canUpdate = account ? hasPermission(account, "node update") : false
  const canDelete = account ? hasPermission(account, "node delete") : false
  const [draft, setDraft] = useState<NodeDraft>({
    name: "",
    hostname: "",
    port: "7171",
    location: "",
  })
  const [editing, setEditing] = useState<NodeView | null>(null)
  const [editDraft, setEditDraft] = useState<NodeDraft>({
    name: "",
    hostname: "",
    port: "7171",
    location: "",
  })
  const [message, setMessage] = useState<string | null>(null)

  const nodes = useQuery({
    queryKey: keys.nodes,
    queryFn: async () => {
      try {
        const { data } = await listNodes({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
    refetchInterval: (query) =>
      (query.state.data ?? []).some((node) => node.status !== "online")
        ? 1_000
        : false,
  })

  const register = useMutation({
    mutationFn: async () => {
      const { data } = await registerNode({
        body: {
          name: draft.name,
          hostname: draft.hostname,
          port: Number(draft.port),
          location: draft.location,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setDraft({ name: "", hostname: "", port: "7171", location: "" })
      setMessage("Node registered.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const edit = useMutation({
    mutationFn: async (input: { id: string; draft: NodeDraft }) => {
      const { data } = await updateNode({
        path: { id: input.id },
        body: {
          name: input.draft.name,
          hostname: input.draft.hostname,
          port: Number(input.draft.port),
          location: input.draft.location,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setEditing(null)
      setMessage("Node updated.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const setStatus = useMutation({
    mutationFn: async (input: { id: string; status: string }) => {
      await updateNode({
        path: { id: input.id },
        body: { status: input.status },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setMessage("Node status updated.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeNode({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setMessage("Node removed.")
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const failure =
    register.error ?? edit.error ?? setStatus.error ?? remove.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title="Nodes" description="Agents that host servers." />

      {canCreate ? (
        <form
          className="grid gap-3 rounded-xl border p-3 sm:grid-cols-2 lg:grid-cols-5"
          onSubmit={(event) => {
            event.preventDefault()
            setMessage(null)
            register.mutate()
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="node-name">Name</Label>
            <Input
              id="node-name"
              required
              value={draft.name}
              onChange={(event) =>
                setDraft({ ...draft, name: event.target.value })
              }
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="node-hostname">Hostname</Label>
            <Input
              id="node-hostname"
              required
              value={draft.hostname}
              onChange={(event) =>
                setDraft({ ...draft, hostname: event.target.value })
              }
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="node-port">Port</Label>
            <Input
              id="node-port"
              type="number"
              required
              value={draft.port}
              onChange={(event) =>
                setDraft({ ...draft, port: event.target.value })
              }
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="node-location">Location</Label>
            <Input
              id="node-location"
              required
              value={draft.location}
              onChange={(event) =>
                setDraft({ ...draft, location: event.target.value })
              }
            />
          </div>
          <div className="flex items-end">
            <Button type="submit" disabled={register.isPending}>
              {register.isPending ? "Registering" : "Register node"}
            </Button>
          </div>
        </form>
      ) : null}

      <ErrorAlert error={failure} />
      <StatusMessage message={message} />

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Name</TableHead>
            <TableHead>Address</TableHead>
            <TableHead>Location</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Last seen</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(nodes.data ?? []).map((node) => (
            <TableRow key={node.id}>
              <TableCell className="font-medium">{node.name}</TableCell>
              <TableCell>
                {node.hostname}:{node.port}
              </TableCell>
              <TableCell>{node.location}</TableCell>
              <TableCell>
                <Badge variant={nodeStatusTone(node.status)}>
                  {node.status}
                </Badge>
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatAge(node.last_seen)}
              </TableCell>
              <TableCell>
                <div className="flex flex-nowrap gap-2">
                  {canUpdate ? (
                    <>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={setStatus.isPending}
                        onClick={() => {
                          setMessage(null)
                          setStatus.mutate({
                            id: node.id,
                            status:
                              node.status === "maintenance"
                                ? "online"
                                : "maintenance",
                          })
                        }}
                      >
                        {node.status === "maintenance"
                          ? "Resume"
                          : "Maintenance"}
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => {
                          setEditing(node)
                          setEditDraft(draftFromNode(node))
                        }}
                      >
                        Edit
                      </Button>
                    </>
                  ) : null}
                  {canDelete ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => {
                        setMessage(null)
                        remove.mutate(node.id)
                      }}
                    >
                      Remove
                    </Button>
                  ) : null}
                </div>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>

      <Dialog
        open={editing !== null}
        onOpenChange={(open) => {
          if (!open) {
            setEditing(null)
          }
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Edit node</DialogTitle>
            <DialogDescription>
              Change the address and label the panel uses for this node.
            </DialogDescription>
          </DialogHeader>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              if (editing) {
                setMessage(null)
                edit.mutate({ id: editing.id, draft: editDraft })
              }
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="edit-node-name">Name</Label>
              <Input
                id="edit-node-name"
                required
                value={editDraft.name}
                onChange={(event) =>
                  setEditDraft({ ...editDraft, name: event.target.value })
                }
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="edit-node-hostname">Hostname</Label>
              <Input
                id="edit-node-hostname"
                required
                value={editDraft.hostname}
                onChange={(event) =>
                  setEditDraft({ ...editDraft, hostname: event.target.value })
                }
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="edit-node-port">Port</Label>
              <Input
                id="edit-node-port"
                type="number"
                required
                value={editDraft.port}
                onChange={(event) =>
                  setEditDraft({ ...editDraft, port: event.target.value })
                }
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="edit-node-location">Location</Label>
              <Input
                id="edit-node-location"
                required
                value={editDraft.location}
                onChange={(event) =>
                  setEditDraft({ ...editDraft, location: event.target.value })
                }
              />
            </div>
            <DialogFooter>
              <Button type="submit" disabled={edit.isPending}>
                {edit.isPending ? "Saving" : "Save"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
