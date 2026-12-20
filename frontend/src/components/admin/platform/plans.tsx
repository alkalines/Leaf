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
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { ErrorAlert } from "@/components/interface/primitives"

import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useDraftSheet } from "@/features/admin/use-draft-sheet"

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
  const {
    open: creatingVps,
    setOpen: setCreatingVps,
    draft: vpsDraft,
    setDraft: setVpsDraft,
    openSheet: openVpsSheet,
    closeSheet: closeVpsSheet,
  } = useDraftSheet(emptyVpsPlanDraft)
  const [deletingVps, setDeletingVps] = useState<VpsPlanView | null>(null)
  const {
    open: creatingUser,
    setOpen: setCreatingUser,
    draft: userDraft,
    setDraft: setUserDraft,
    openSheet: openUserSheet,
    closeSheet: closeUserSheet,
  } = useDraftSheet(emptyUserPlanDraft)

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
      closeVpsSheet()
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
      closeUserSheet()
      invalidate()
    },
  })

  const vpsFailure = createVps.error ?? removeVps.error
  const userFailure = createUser.error

  const vpsColumns = useMemo<ColumnDef<DataGridFeatures, VpsPlanView>[]>(
    () =>
      tableColumns<VpsPlanView>([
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
          id: "cores",
          title: "Cores",
          cell: (row) => row.resources.cores,
        },
        {
          id: "memory",
          title: "Memory",
          cell: (row) => row.resources.memory_mb,
        },
        {
          id: "disk",
          title: "Disk",
          cell: (row) => row.resources.disk_gb,
        },
        {
          id: "enabled",
          title: "Enabled",
          cell: (row) => (
            <StatusBadge tone={activeStatusTone(row.enabled)}>
              {row.enabled ? "yes" : "no"}
            </StatusBadge>
          ),
        },
      ]),
    [],
  )

  const userColumns = useMemo<ColumnDef<DataGridFeatures, UserPlanView>[]>(
    () =>
      tableColumns<UserPlanView>([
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
          id: "max_servers",
          title: "Max servers",
          cell: (row) => row.caps.max_servers ?? "unlimited",
        },
      ]),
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
              openVpsSheet()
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
              openUserSheet()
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
        <Field id="vps-plan-name" label="Name">
          <Input
            id="vps-plan-name"
            required
            value={vpsDraft.name}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, name: event.target.value })
            }
          />
        </Field>
        <Field id="vps-plan-cores" label="Cores">
          <Input
            id="vps-plan-cores"
            type="number"
            required
            value={vpsDraft.cores}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, cores: event.target.value })
            }
          />
        </Field>
        <Field id="vps-plan-memory" label="Memory MB">
          <Input
            id="vps-plan-memory"
            type="number"
            required
            value={vpsDraft.memory}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, memory: event.target.value })
            }
          />
        </Field>
        <Field id="vps-plan-disk" label="Disk GB">
          <Input
            id="vps-plan-disk"
            type="number"
            required
            value={vpsDraft.disk}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, disk: event.target.value })
            }
          />
        </Field>
        <Field id="vps-plan-bandwidth" label="Bandwidth GB">
          <Input
            id="vps-plan-bandwidth"
            type="number"
            required
            value={vpsDraft.bandwidth}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, bandwidth: event.target.value })
            }
          />
        </Field>
        <Field id="vps-plan-reinstall" label="Reinstall limit">
          <Input
            id="vps-plan-reinstall"
            type="number"
            required
            value={vpsDraft.reinstall}
            onChange={(event) =>
              setVpsDraft({ ...vpsDraft, reinstall: event.target.value })
            }
          />
        </Field>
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
        <Field id="user-plan-name" label="Name">
          <Input
            id="user-plan-name"
            required
            value={userDraft.name}
            onChange={(event) =>
              setUserDraft({ ...userDraft, name: event.target.value })
            }
          />
        </Field>
      </FormSheet>

      <ConfirmDialog
        open={deletingVps !== null}
        onOpenChange={(open) => !open && setDeletingVps(null)}
        title="Delete VPS plan"
        description={
          <>
            Delete {deletingVps?.name}? Servers using it keep their resources.
          </>
        }
        confirmLabel="Delete"
        pending={removeVps.isPending}
        onConfirm={() => {
          if (deletingVps) removeVps.mutate(deletingVps.id)
        }}
      />
    </div>
  )
}
