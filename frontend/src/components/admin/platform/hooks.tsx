import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
import { type HookView, registerHook, unregisterHook } from "@/client"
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
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchArrayPage } from "@/features/admin/query"
import { ResourceTable, RowActions } from "@/features/admin/resource-table"

const hooksKey = ["platform", "hooks"] as const
const hookPoint = "pre_create_server"

type HookDraft = {
  point: string
  extension: string
  priority: string
}

const emptyDraft: HookDraft = {
  point: "server_create",
  extension: "",
  priority: "0",
}

/// Extension hooks registered at lifecycle points.
export function HooksSettings() {
  const queryClient = useQueryClient()
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<HookDraft>(emptyDraft)
  const [deleting, setDeleting] = useState<HookView | null>(null)

  const register = useMutation({
    mutationFn: async () => {
      await registerHook({
        body: {
          point: draft.point,
          extension: draft.extension,
          priority: Number(draft.priority),
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      setDraft(emptyDraft)
      void queryClient.invalidateQueries({ queryKey: hooksKey })
    },
  })

  const remove = useMutation({
    mutationFn: async (input: { point: string; extension: string }) => {
      await unregisterHook({
        path: { point: input.point, extension: input.extension },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeleting(null)
      void queryClient.invalidateQueries({ queryKey: hooksKey })
    },
  })

  const failure = register.error ?? remove.error

  const columns = useMemo<ColumnDef<DataGridFeatures, HookView>[]>(
    () => [
      {
        accessorKey: "point",
        id: "point",
        header: ({ column }) => (
          <DataGridColumnHeader title="Point" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.point}</span>
        ),
        minSize: 160,
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "extension",
        header: ({ column }) => (
          <DataGridColumnHeader title="Extension" column={column} visibility />
        ),
        cell: ({ row }) => row.original.extension,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "priority",
        header: ({ column }) => (
          <DataGridColumnHeader title="Priority" column={column} visibility />
        ),
        cell: ({ row }) => row.original.priority,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "actions",
        header: () => null,
        cell: ({ row }) => (
          <RowActions
            label={row.original.extension}
            actions={[
              {
                label: "Unregister",
                destructive: true,
                disabled: remove.isPending,
                onSelect: () => setDeleting(row.original),
              },
            ]}
          />
        ),
        size: 56,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
    ],
    [remove.isPending],
  )

  return (
    <div className="flex flex-col gap-4">
      <ErrorAlert error={failure} />

      <ResourceTable
        title="Hooks"
        description="Extension hooks registered at lifecycle points."
        columns={columns}
        getRowId={(hook) => `${hook.point}-${hook.extension}`}
        queryKey={hooksKey}
        query={(request) =>
          fetchArrayPage<HookView>(
            "/api/v1/hooks",
            { ...request, filters: { point: hookPoint } },
            (hook) => `${hook.point} ${hook.extension}`,
          )
        }
        searchPlaceholder="Search hooks…"
        actions={
          <Button
            onClick={() => {
              setDraft(emptyDraft)
              setCreating(true)
            }}
          >
            Add hook
          </Button>
        }
      />

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Add hook"
        description="Register an extension at a lifecycle point."
        submitLabel="Register hook"
        pending={register.isPending}
        error={register.error}
        onSubmit={() => register.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="hook-point">Point</Label>
          <Input
            id="hook-point"
            required
            value={draft.point}
            onChange={(event) =>
              setDraft({ ...draft, point: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="hook-extension">Extension</Label>
          <Input
            id="hook-extension"
            required
            value={draft.extension}
            onChange={(event) =>
              setDraft({ ...draft, extension: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="hook-priority">Priority</Label>
          <Input
            id="hook-priority"
            type="number"
            required
            value={draft.priority}
            onChange={(event) =>
              setDraft({ ...draft, priority: event.target.value })
            }
          />
        </div>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Unregister hook</AlertDialogTitle>
            <AlertDialogDescription>
              Unregister {deleting?.extension} from {deleting?.point}?
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deleting) {
                  remove.mutate({
                    point: deleting.point,
                    extension: deleting.extension,
                  })
                }
              }}
            >
              Unregister
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
