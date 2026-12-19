import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import {
  CalendarClock,
  Download,
  Pause,
  Play,
  Plus,
  Trash2,
  Upload,
} from "lucide-react"
import { useMemo, useState } from "react"
import {
  createServerSchedule,
  createServerScheduleTask,
  deleteServerSchedule,
  deleteServerScheduleTask,
  executeServerSchedule,
  exportServerSchedule,
  importServerSchedule,
  type ScheduleTaskView,
  type ScheduleView,
  type TaskTypeView,
  updateServerSchedule,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import { PageHeader, Surface } from "@/components/interface/primitives"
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
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import {
  fetchAllPages,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import {
  ResourceTable,
  type ResourceTableAction,
  type RowAction,
} from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"
import { toApiError } from "@/lib/api"

function localPage<T extends object>(
  items: T[],
  request: PageRequest,
  label: (item: T) => string,
): Page<T> {
  const filtered = filterItems(items, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) => label(item).toLowerCase().includes(term))
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

/// Per-server cron schedules and their tasks.
export function SchedulesPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [deletingSchedule, setDeletingSchedule] = useState<ScheduleView | null>(
    null,
  )
  const [deletingTask, setDeletingTask] = useState<ScheduleTaskView | null>(
    null,
  )
  const [exported, setExported] = useState("")
  const [creating, setCreating] = useState(false)
  const [name, setName] = useState("")
  const [minute, setMinute] = useState("0")
  const [hour, setHour] = useState("0")
  const [dayOfMonth, setDayOfMonth] = useState("*")
  const [month, setMonth] = useState("*")
  const [dayOfWeek, setDayOfWeek] = useState("*")
  const [timezone, setTimezone] = useState("UTC")
  const [importing, setImporting] = useState(false)
  const [importUrl, setImportUrl] = useState("")
  const [addingTask, setAddingTask] = useState(false)
  const [taskAction, setTaskAction] = useState("power")
  const [taskPayload, setTaskPayload] = useState("")
  const [taskOffset, setTaskOffset] = useState("0")

  const schedules = useQuery({
    queryKey: ["server", serverId, "schedules"],
    queryFn: async () => {
      try {
        return await fetchAllPages<ScheduleView>(
          `/api/v1/servers/${serverId}/schedules`,
          { perPage: 200 },
        )
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const taskTypes = useQuery({
    queryKey: ["task-types"],
    queryFn: async () => {
      try {
        return await fetchAllPages<TaskTypeView>("/api/v1/task-types", {
          perPage: 200,
        })
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const scheduleRows = schedules.data ?? []
  const selected = scheduleRows.find((schedule) => schedule.id === selectedId)
  const registeredTaskTypes = taskTypes.data ?? []
  const selectedTaskAction = registeredTaskTypes.some(
    (type) => type.action === taskAction,
  )
    ? taskAction
    : (registeredTaskTypes[0]?.action ?? taskAction)

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", serverId, "schedules"],
    })
  }

  const resetCreateForm = () => {
    setName("")
    setMinute("0")
    setHour("0")
    setDayOfMonth("*")
    setMonth("*")
    setDayOfWeek("*")
    setTimezone("UTC")
  }

  const create = useMutation({
    mutationFn: async () => {
      await createServerSchedule({
        path: { id: serverId },
        body: {
          name,
          minute,
          hour,
          day_of_month: dayOfMonth,
          month,
          day_of_week: dayOfWeek,
          timezone,
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setCreating(false)
      resetCreateForm()
      invalidate()
    },
  })

  const remove = useMutation({
    mutationFn: async (schedule: string) => {
      await deleteServerSchedule({
        path: { id: serverId, schedule },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeletingSchedule(null)
      invalidate()
    },
  })

  const execute = useMutation({
    mutationFn: async (schedule: string) => {
      await executeServerSchedule({
        path: { id: serverId, schedule },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const toggleActive = useMutation({
    mutationFn: async (input: { schedule: string; active: boolean }) => {
      await updateServerSchedule({
        path: { id: serverId, schedule: input.schedule },
        body: { active: !input.active },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const exportSchedule = useMutation({
    mutationFn: async (schedule: string) => {
      const { data } = await exportServerSchedule({
        path: { id: serverId, schedule },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      setExported(JSON.stringify(data ?? {}, null, 2))
    },
  })

  const importSchedule = useMutation({
    mutationFn: async () => {
      await importServerSchedule({
        path: { id: serverId },
        body: { url: importUrl },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setImporting(false)
      setImportUrl("")
      invalidate()
    },
  })

  const createTask = useMutation({
    mutationFn: async () => {
      if (selectedId === null) {
        return
      }
      await createServerScheduleTask({
        path: { id: serverId, schedule: selectedId },
        body: {
          action: selectedTaskAction,
          payload: taskPayload,
          offset: Number(taskOffset),
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setAddingTask(false)
      setTaskPayload("")
      setTaskOffset("0")
      invalidate()
    },
  })

  const removeTask = useMutation({
    mutationFn: async (task: string) => {
      if (selectedId === null) {
        return
      }
      await deleteServerScheduleTask({
        path: { id: serverId, schedule: selectedId, task },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setDeletingTask(null)
      invalidate()
    },
  })

  const scheduleColumns = useMemo<ColumnDef<DataGridFeatures, ScheduleView>[]>(
    () => [
      {
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: false,
        enableHiding: false,
        enableResizing: false,
      },
      {
        id: "cron",
        header: ({ column }) => (
          <DataGridColumnHeader title="Cron" column={column} visibility />
        ),
        cell: ({ row }) =>
          `${row.original.minute} ${row.original.hour} ${row.original.day_of_month} ${row.original.month} ${row.original.day_of_week}`,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "timezone",
        header: ({ column }) => (
          <DataGridColumnHeader title="Timezone" column={column} visibility />
        ),
        cell: ({ row }) => row.original.timezone,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "next_run_at",
        header: ({ column }) => (
          <DataGridColumnHeader title="Next run" column={column} visibility />
        ),
        cell: ({ row }) => row.original.next_run_at,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "active",
        header: ({ column }) => (
          <DataGridColumnHeader title="State" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant="outline">
            {row.original.active ? "Active" : "Inactive"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const taskColumns = useMemo<ColumnDef<DataGridFeatures, ScheduleTaskView>[]>(
    () => [
      {
        id: "sequence",
        header: ({ column }) => (
          <DataGridColumnHeader title="Sequence" column={column} visibility />
        ),
        cell: ({ row }) => row.original.sequence,
        minSize: 80,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "action",
        header: ({ column }) => (
          <DataGridColumnHeader title="Action" column={column} visibility />
        ),
        cell: ({ row }) => row.original.action,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "payload",
        header: ({ column }) => (
          <DataGridColumnHeader title="Payload" column={column} visibility />
        ),
        cell: ({ row }) => row.original.payload,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "offset",
        header: ({ column }) => (
          <DataGridColumnHeader title="Offset" column={column} visibility />
        ),
        cell: ({ row }) => row.original.offset,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  const failure =
    schedules.error ??
    taskTypes.error ??
    create.error ??
    remove.error ??
    execute.error ??
    toggleActive.error ??
    exportSchedule.error ??
    importSchedule.error ??
    createTask.error ??
    removeTask.error

  const scheduleActions: ResourceTableAction[] = []
  if (access.can("schedule.create")) {
    scheduleActions.push({
      label: "Create schedule",
      icon: Plus,
      onClick: () => {
        resetCreateForm()
        setCreating(true)
      },
    })
    scheduleActions.push({
      label: "Import from URL",
      icon: Upload,
      onClick: () => {
        setImportUrl("")
        setImporting(true)
      },
    })
  }

  const tasks = selected?.tasks ?? []

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Schedules"
        description="Cron schedules and the tasks they run for this server."
      />
      <ErrorAlert error={failure} />
      <ResourceTable
        title="Schedules"
        description="Scheduled actions for this server."
        columns={scheduleColumns}
        getRowId={(schedule) => schedule.id}
        getRowLabel={(schedule) => schedule.name}
        queryKey={[
          "server",
          serverId,
          "schedules",
          "table",
          scheduleRows
            .map(
              (schedule) =>
                `${schedule.id}:${schedule.active}:${schedule.tasks.length}`,
            )
            .join(","),
        ]}
        query={async (request) =>
          localPage(
            scheduleRows,
            request,
            (schedule) =>
              `${schedule.name} ${schedule.timezone} ${schedule.next_run_at}`,
          )
        }
        searchPlaceholder="Search schedules…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "active", label: "Active", type: "boolean" },
          { key: "timezone", label: "Timezone", type: "text" },
          { key: "next_run_at", label: "Next run", type: "text" },
        ]}
        empty="No schedules yet."
        actions={scheduleActions.length > 0 ? scheduleActions : undefined}
        rowActions={(schedule) => {
          const actions: RowAction[] = [
            {
              label: "Tasks",
              icon: CalendarClock,
              onSelect: () => setSelectedId(schedule.id),
            },
          ]
          if (access.can("schedule.update")) {
            actions.push({
              label: "Run now",
              icon: Play,
              disabled: execute.isPending,
              onSelect: () => execute.mutate(schedule.id),
            })
            actions.push({
              label: schedule.active ? "Disable" : "Enable",
              icon: schedule.active ? Pause : Play,
              disabled: toggleActive.isPending,
              onSelect: () =>
                toggleActive.mutate({
                  schedule: schedule.id,
                  active: schedule.active,
                }),
            })
          }
          actions.push({
            label: "Export",
            icon: Download,
            disabled: exportSchedule.isPending,
            onSelect: () => exportSchedule.mutate(schedule.id),
          })
          if (access.can("schedule.delete")) {
            actions.push({
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: remove.isPending,
              onSelect: () => setDeletingSchedule(schedule),
            })
          }
          return actions
        }}
      />

      {exported ? (
        <Surface className="p-3">
          <pre className="max-h-64 overflow-auto text-xs">{exported}</pre>
        </Surface>
      ) : null}

      {selected ? (
        <ResourceTable
          title={`Tasks for ${selected.name}`}
          description="Tasks run in sequence when the schedule fires."
          columns={taskColumns}
          getRowId={(task) => task.id}
          getRowLabel={(task) => `${task.action} ${task.sequence}`}
          queryKey={[
            "server",
            serverId,
            "schedules",
            "tasks",
            selected.id,
            tasks
              .map((task) => `${task.id}:${task.action}:${task.payload}`)
              .join(","),
          ]}
          query={async (request) =>
            localPage(
              tasks,
              request,
              (task) => `${task.action} ${task.payload}`,
            )
          }
          searchPlaceholder="Search tasks…"
          filters={[
            { key: "sequence", label: "Sequence", type: "number" },
            { key: "action", label: "Action", type: "text" },
            { key: "payload", label: "Payload", type: "text" },
            { key: "offset", label: "Offset", type: "number" },
          ]}
          empty="No tasks."
          showRowActions={access.can("schedule.update")}
          actions={
            access.can("schedule.update")
              ? [
                  {
                    label: "Add task",
                    icon: Plus,
                    onClick: () => {
                      setTaskAction(registeredTaskTypes[0]?.action ?? "power")
                      setTaskPayload("")
                      setTaskOffset("0")
                      setAddingTask(true)
                    },
                  },
                ]
              : undefined
          }
          rowActions={(task) => [
            {
              label: "Delete",
              icon: Trash2,
              destructive: true,
              disabled: removeTask.isPending,
              onSelect: () => setDeletingTask(task),
            },
          ]}
        />
      ) : null}

      <FormSheet
        open={creating}
        onOpenChange={setCreating}
        title="Create schedule"
        description="Schedule a cron job for this server."
        submitLabel="Create schedule"
        pending={create.isPending}
        error={create.error}
        onSubmit={() => create.mutate()}
      >
        <Field
          id="schedule-name"
          label="Name"
          value={name}
          onChange={setName}
          required
        />
        <Field
          id="schedule-minute"
          label="Minute"
          value={minute}
          onChange={setMinute}
          required
        />
        <Field
          id="schedule-hour"
          label="Hour"
          value={hour}
          onChange={setHour}
          required
        />
        <Field
          id="schedule-day"
          label="Day of month"
          value={dayOfMonth}
          onChange={setDayOfMonth}
          required
        />
        <Field
          id="schedule-month"
          label="Month"
          value={month}
          onChange={setMonth}
          required
        />
        <Field
          id="schedule-weekday"
          label="Day of week"
          value={dayOfWeek}
          onChange={setDayOfWeek}
          required
        />
        <Field
          id="schedule-timezone"
          label="Timezone"
          value={timezone}
          onChange={setTimezone}
          required
        />
      </FormSheet>

      <FormSheet
        open={importing}
        onOpenChange={setImporting}
        title="Import schedule"
        description="Import a portable schedule document from a URL."
        submitLabel="Import from URL"
        pending={importSchedule.isPending}
        error={importSchedule.error}
        onSubmit={() => importSchedule.mutate()}
      >
        <Field
          id="schedule-import-url"
          label="Schedule document URL"
          value={importUrl}
          onChange={setImportUrl}
          required
        />
      </FormSheet>

      <FormSheet
        open={addingTask}
        onOpenChange={setAddingTask}
        title={`Add task to ${selected?.name ?? "schedule"}`}
        description="Choose an action and its payload."
        submitLabel="Add task"
        pending={createTask.isPending}
        error={createTask.error}
        onSubmit={() => createTask.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="schedule-task-action">Action</Label>
          <SelectInput
            id="schedule-task-action"
            value={selectedTaskAction}
            onChange={setTaskAction}
          >
            {registeredTaskTypes.map((type) => (
              <SelectOption key={type.action} value={type.action}>
                {type.action}
                {type.extension ? ` (${type.extension})` : null}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="schedule-task-payload"
          label="Payload"
          value={taskPayload}
          onChange={setTaskPayload}
        />
        <Field
          id="schedule-task-offset"
          label="Offset (seconds)"
          type="number"
          value={taskOffset}
          onChange={setTaskOffset}
        />
      </FormSheet>

      <AlertDialog
        open={deletingSchedule !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeletingSchedule(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete schedule</AlertDialogTitle>
            <AlertDialogDescription>
              Delete {deletingSchedule?.name}? Its tasks are removed too.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => {
                if (deletingSchedule) {
                  remove.mutate(deletingSchedule.id)
                }
              }}
            >
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={deletingTask !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeletingTask(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete task</AlertDialogTitle>
            <AlertDialogDescription>
              Delete task {deletingTask?.action}? The remaining tasks shift
              down.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeTask.isPending}
              onClick={() => {
                if (deletingTask) {
                  removeTask.mutate(deletingTask.id)
                }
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
