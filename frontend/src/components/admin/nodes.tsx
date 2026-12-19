import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import { toast } from "sonner"
import {
  listNodes,
  type NodeView,
  registerNode,
  removeNode,
  updateNode,
} from "@/client"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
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
import { SelectInput, SelectOption } from "@/features/admin/kit"
import { useSession } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { formatAge } from "@/lib/time"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"

type NodeDraft = {
  name: string
  hostname: string
  port: string
  location: string
}

type NodeFilters = {
  status: string
  kind: string
  tag: string
  name: string
  sort: string
  direction: string
}

const defaultFilters: NodeFilters = {
  status: "",
  kind: "",
  tag: "",
  name: "",
  sort: "name",
  direction: "asc",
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
  const { t } = useTranslation()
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
  const [filters, setFilters] = useState<NodeFilters>(defaultFilters)
  const [draftFilters, setDraftFilters] = useState<NodeFilters>(defaultFilters)

  const nodes = useQuery({
    queryKey: [
      ...keys.nodes,
      filters.status,
      filters.kind,
      filters.tag,
      filters.name,
      filters.sort,
      filters.direction,
    ],
    queryFn: async () => {
      try {
        const { data } = await listNodes({
          query: {
            status: filters.status === "" ? undefined : filters.status,
            kind: filters.kind === "" ? undefined : filters.kind,
            tag: filters.tag === "" ? undefined : filters.tag,
            name: filters.name === "" ? undefined : filters.name,
            sort: filters.sort === "" ? undefined : filters.sort,
            direction: filters.direction === "" ? undefined : filters.direction,
          },
          throwOnError: true,
        })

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
      toast.success(t("admin.nodes.registered"))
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
      toast.success(t("admin.nodes.updated"))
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
      toast.success(t("admin.nodes.statusUpdated"))
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeNode({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      toast.success(t("admin.nodes.removed"))
      void queryClient.invalidateQueries({ queryKey: keys.nodes })
    },
  })

  const failure =
    register.error ?? edit.error ?? setStatus.error ?? remove.error

  const columns: ColumnDef<DataGridFeatures, NodeView>[] = [
    {
      accessorKey: "name",
      id: "name",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.name")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => (
        <Link
          to="/admin/nodes/$nodeId"
          params={{ nodeId: row.original.id }}
          className="font-medium hover:underline"
        >
          {row.original.name}
        </Link>
      ),
      minSize: 140,
      enableSorting: true,
      enableHiding: false,
      enableResizing: true,
    },
    {
      id: "address",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.address")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => `${row.original.hostname}:${row.original.port}`,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "location",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.location")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => row.original.location,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "status",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("common.status")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => (
        <Badge variant={nodeStatusTone(row.original.status)}>
          {row.original.status}
        </Badge>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "last_seen",
      header: ({ column }) => (
        <DataGridColumnHeader
          title={t("admin.nodes.lastSeen")}
          column={column}
          visibility
        />
      ),
      cell: ({ row }) => (
        <span className="text-muted-foreground">
          {formatAge(row.original.last_seen)}
        </span>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actions",
      header: () => null,
      cell: ({ row }) => (
        <div className="flex flex-nowrap gap-2">
          {canUpdate ? (
            <>
              <Button
                variant="outline"
                size="sm"
                disabled={setStatus.isPending}
                onClick={() => {
                  setStatus.mutate({
                    id: row.original.id,
                    status:
                      row.original.status === "maintenance"
                        ? "online"
                        : "maintenance",
                  })
                }}
              >
                {row.original.status === "maintenance"
                  ? t("admin.nodes.resume")
                  : t("admin.nodes.maintenance")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setEditing(row.original)
                  setEditDraft(draftFromNode(row.original))
                }}
              >
                {t("common.edit")}
              </Button>
            </>
          ) : null}
          {canDelete ? (
            <Button
              variant="destructive"
              size="sm"
              disabled={remove.isPending}
              onClick={() => {
                remove.mutate(row.original.id)
              }}
            >
              {t("common.remove")}
            </Button>
          ) : null}
        </div>
      ),
      size: 220,
      enableSorting: false,
      enableHiding: false,
      enableResizing: false,
    },
  ]

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.nodes.title")}
        description={t("admin.nodes.description")}
      />

      {canCreate ? (
        <form
          className="grid gap-3 rounded-xl border p-3 sm:grid-cols-2 lg:grid-cols-5"
          onSubmit={(event) => {
            event.preventDefault()
            register.mutate()
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="node-name">{t("common.name")}</Label>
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
            <Label htmlFor="node-hostname">{t("common.hostname")}</Label>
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
            <Label htmlFor="node-port">{t("common.port")}</Label>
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
            <Label htmlFor="node-location">{t("common.location")}</Label>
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
              {register.isPending
                ? t("admin.nodes.registering")
                : t("admin.nodes.register")}
            </Button>
          </div>
        </form>
      ) : null}

      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border bg-card p-4"
        onSubmit={(event) => {
          event.preventDefault()
          setFilters({
            ...draftFilters,
            name: draftFilters.name.trim(),
            tag: draftFilters.tag.trim(),
          })
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-name-filter">
            {t("admin.nodes.filterName")}
          </Label>
          <Input
            id="node-name-filter"
            value={draftFilters.name}
            onChange={(event) =>
              setDraftFilters({ ...draftFilters, name: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-status-filter">{t("common.status")}</Label>
          <SelectInput
            id="node-status-filter"
            value={draftFilters.status}
            onChange={(value) =>
              setDraftFilters({ ...draftFilters, status: value })
            }
            className="w-40"
          >
            <SelectOption value="">{t("admin.nodes.allStatuses")}</SelectOption>
            <SelectOption value="online">online</SelectOption>
            <SelectOption value="offline">offline</SelectOption>
            <SelectOption value="maintenance">maintenance</SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-kind-filter">{t("common.kind")}</Label>
          <SelectInput
            id="node-kind-filter"
            value={draftFilters.kind}
            onChange={(value) =>
              setDraftFilters({ ...draftFilters, kind: value })
            }
            className="w-44"
          >
            <SelectOption value="">{t("admin.nodes.allKinds")}</SelectOption>
            <SelectOption value="container">
              {t("servers.list.kind.container")}
            </SelectOption>
            <SelectOption value="vm">{t("servers.list.kind.vm")}</SelectOption>
            <SelectOption value="game">
              {t("servers.list.kind.game")}
            </SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-tag-filter">{t("admin.nodes.filterTag")}</Label>
          <Input
            id="node-tag-filter"
            value={draftFilters.tag}
            onChange={(event) =>
              setDraftFilters({ ...draftFilters, tag: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-sort">{t("admin.nodes.sortBy")}</Label>
          <SelectInput
            id="node-sort"
            value={draftFilters.sort}
            onChange={(value) =>
              setDraftFilters({ ...draftFilters, sort: value })
            }
            className="w-40"
          >
            <SelectOption value="name">{t("common.name")}</SelectOption>
            <SelectOption value="status">{t("common.status")}</SelectOption>
            <SelectOption value="location">{t("common.location")}</SelectOption>
            <SelectOption value="last_seen">
              {t("admin.nodes.lastSeen")}
            </SelectOption>
          </SelectInput>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="node-direction">{t("admin.nodes.direction")}</Label>
          <SelectInput
            id="node-direction"
            value={draftFilters.direction}
            onChange={(value) =>
              setDraftFilters({ ...draftFilters, direction: value })
            }
            className="w-40"
          >
            <SelectOption value="asc">
              {t("admin.nodes.ascending")}
            </SelectOption>
            <SelectOption value="desc">
              {t("admin.nodes.descending")}
            </SelectOption>
          </SelectInput>
        </div>
        <Button type="submit">{t("common.applyFilters")}</Button>
        <Button
          type="button"
          variant="outline"
          onClick={() => {
            setDraftFilters(defaultFilters)
            setFilters(defaultFilters)
          }}
        >
          {t("admin.nodes.clearFilters")}
        </Button>
      </form>

      <ErrorAlert error={failure} />

      <DataGridCard
        title={t("admin.nodes.inventory")}
        description={t("admin.nodes.inventoryDesc")}
        columns={columns}
        data={nodes.data ?? []}
        getRowId={(node) => node.id}
      />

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
            <DialogTitle>{t("admin.nodes.edit")}</DialogTitle>
            <DialogDescription>{t("admin.nodes.editDesc")}</DialogDescription>
          </DialogHeader>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              if (editing) {
                edit.mutate({ id: editing.id, draft: editDraft })
              }
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="edit-node-name">{t("common.name")}</Label>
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
              <Label htmlFor="edit-node-hostname">{t("common.hostname")}</Label>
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
              <Label htmlFor="edit-node-port">{t("common.port")}</Label>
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
              <Label htmlFor="edit-node-location">{t("common.location")}</Label>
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
                {edit.isPending ? t("common.saving") : t("common.save")}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
