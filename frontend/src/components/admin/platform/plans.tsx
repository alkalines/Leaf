import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import {
  createUserPlan,
  createVpsPlan,
  deleteVpsPlan,
  type UserPlanView,
  type VpsPlanView,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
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
import { Badge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"

const vpsPlansKey = ["platform", "vps-plans"] as const
const userPlansKey = ["platform", "user-plans"] as const

type VpsPlanDraft = {
  name: string
  cores: string
  memory: string
  disk: string
  bandwidth: string
  reinstall: string
}

const emptyVpsPlanDraft: VpsPlanDraft = {
  name: "",
  cores: "1",
  memory: "1024",
  disk: "10",
  bandwidth: "1000",
  reinstall: "0",
}

type UserPlanDraft = {
  name: string
}

const emptyUserPlanDraft: UserPlanDraft = {
  name: "",
}

/// VPS and user plans.
export function PlansSettings() {
  const queryClient = useQueryClient()
  const [creatingVps, setCreatingVps] = useState(false)
  const [vpsDraft, setVpsDraft] = useState<VpsPlanDraft>(emptyVpsPlanDraft)
  const [deletingVps, setDeletingVps] = useState<VpsPlanView | null>(null)
  const [creatingUser, setCreatingUser] = useState(false)
  const [userDraft, setUserDraft] = useState<UserPlanDraft>(emptyUserPlanDraft)

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: vpsPlansKey })
    void queryClient.invalidateQueries({ queryKey: userPlansKey })
  }

  const createVps = useMutation({
    mutationFn: async () => {
      await createVpsPlan({
        body: {
          name: vpsDraft.name,
          reinstall_limit: Number(vpsDraft.reinstall),
          resources: {
            cores: Number(vpsDraft.cores),
            memory_mb: Number(vpsDraft.memory),
            disk_gb: Number(vpsDraft.disk),
            bandwidth_gb: Number(vpsDraft.bandwidth),
          },
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingVps(false)
      setVpsDraft(emptyVpsPlanDraft)
      invalidate()
    },
  })

  const removeVps = useMutation({
    mutationFn: async (id: string) => {
      await deleteVpsPlan({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeletingVps(null)
      invalidate()
    },
  })

  const createUser = useMutation({
    mutationFn: async () => {
      await createUserPlan({
        body: { name: userDraft.name, caps: {} },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreatingUser(false)
      setUserDraft(emptyUserPlanDraft)
      invalidate()
    },
  })

  const vpsFailure = createVps.error ?? removeVps.error
  const userFailure = createUser.error

  const vpsColumns = useMemo<ColumnDef<DataGridFeatures, VpsPlanView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "cores",
        header: ({ column }) => (
          <DataGridColumnHeader title="Cores" column={column} visibility />
        ),
        cell: ({ row }) => row.original.resources.cores,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "memory",
        header: ({ column }) => (
          <DataGridColumnHeader title="Memory" column={column} visibility />
        ),
        cell: ({ row }) => row.original.resources.memory_mb,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "disk",
        header: ({ column }) => (
          <DataGridColumnHeader title="Disk" column={column} visibility />
        ),
        cell: ({ row }) => row.original.resources.disk_gb,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "enabled",
        header: ({ column }) => (
          <DataGridColumnHeader title="Enabled" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={row.original.enabled ? "default" : "outline"}>
            {row.original.enabled ? "yes" : "no"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const userColumns = useMemo<ColumnDef<DataGridFeatures, UserPlanView>[]>(
    () => [
      {
        accessorKey: "name",
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "max_servers",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Max servers"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.caps.max_servers ?? "unlimited",
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={vpsFailure} />

      <ResourceTable
        title="VPS plans"
        description="Resource packages offered when creating VPS servers."
        columns={vpsColumns}
        getRowId={(plan) => plan.id}
        getRowLabel={(plan) => plan.name}
        queryKey={vpsPlansKey}
        query={(request) =>
          fetchPage<VpsPlanView>("/api/v1/plans/vps", request)
        }
        searchPlaceholder="Search VPS plans…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "resources.cores", label: "Cores", type: "text" },
          { key: "resources.memory_mb", label: "Memory", type: "text" },
          { key: "resources.disk_gb", label: "Disk", type: "text" },
          { key: "enabled", label: "Enabled", type: "text" },
        ]}
        rowActions={(plan) => {
          const actions: RowAction[] = [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeVps.isPending,
              onSelect: () => setDeletingVps(plan),
            },
          ]
          return actions
        }}
        actions={[
          {
            label: "Add VPS plan",
            icon: Plus,
            onClick: () => {
              setVpsDraft(emptyVpsPlanDraft)
              setCreatingVps(true)
            },
          },
        ]}
      />

      <ErrorAlert error={userFailure} />

      <ResourceTable
        title="User plans"
        description="Account limits assignable to users."
        columns={userColumns}
        getRowId={(plan) => plan.id}
        queryKey={userPlansKey}
        query={(request) =>
          fetchPage<UserPlanView>("/api/v1/plans/user", request)
        }
        searchPlaceholder="Search user plans…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "caps.max_servers", label: "Max servers", type: "text" },
        ]}
        showRowActions={false}
        actions={[
          {
            label: "Add user plan",
            icon: Plus,
            onClick: () => {
              setUserDraft(emptyUserPlanDraft)
              setCreatingUser(true)
            },
          },
        ]}
      />

      <FormSheet
        open={creatingVps}
        onOpenChange={setCreatingVps}
        title="Add VPS plan"
        description="Define a VPS resource package."
        submitLabel="Create plan"
        pending={createVps.isPending}
        error={createVps.error}
        onSubmit={() => createVps.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-name">Name</Label>
          <Input
            id="vps-plan-name"
            required
            value={vpsDraft.name}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, name: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-cores">Cores</Label>
          <Input
            id="vps-plan-cores"
            type="number"
            required
            value={vpsDraft.cores}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, cores: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-memory">Memory MB</Label>
          <Input
            id="vps-plan-memory"
            type="number"
            required
            value={vpsDraft.memory}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, memory: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-disk">Disk GB</Label>
          <Input
            id="vps-plan-disk"
            type="number"
            required
            value={vpsDraft.disk}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, disk: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-bandwidth">Bandwidth GB</Label>
          <Input
            id="vps-plan-bandwidth"
            type="number"
            required
            value={vpsDraft.bandwidth}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, bandwidth: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="vps-plan-reinstall">Reinstall limit</Label>
          <Input
            id="vps-plan-reinstall"
            type="number"
            required
            value={vpsDraft.reinstall}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, reinstall: event.target.value })
            }
          />
        </div>
      </FormSheet>

      <FormSheet
        open={creatingUser}
        onOpenChange={setCreatingUser}
        title="Add user plan"
        description="Create an account plan."
        submitLabel="Create user plan"
        pending={createUser.isPending}
        error={createUser.error}
        onSubmit={() => createUser.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="user-plan-name">Name</Label>
          <Input
            id="user-plan-name"
            required
            value={userDraft.name}
            onChange={(event) =>
              setUserDraft({ ...userDraft, name: event.target.value })
            }
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={deletingVps !== null}
        onOpenChange={(open) => !open && setDeletingVps(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete VPS plan</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingVps?.name}? Servers using it keep their resources.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeVps.isPending}
              onClick={() => {
                if (deletingVps) removeVps.mutate(deletingVps.id)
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
