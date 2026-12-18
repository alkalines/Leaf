import { useState } from "react"
import type { ServerView } from "@/client"
import {
  createServerSchedule,
  createServerScheduleTask,
  deleteServerSchedule,
  deleteServerScheduleTask,
  executeServerSchedule,
  exportServerSchedule,
  importServerSchedule,
  listServerSchedules,
  listTaskTypes,
  updateServerSchedule,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"
import { type MessageKey, useTranslation } from "@/lib/i18n"

const TASK_ACTION_LABELS: Record<string, MessageKey> = {
  power: "servers.schedules.action.power",
  command: "servers.schedules.action.command",
  delete_files: "servers.schedules.action.deleteFiles",
  backup: "servers.schedules.action.backup",
}

function taskActionLabel(
  t: (key: MessageKey) => string,
  action: string,
): string {
  const key = TASK_ACTION_LABELS[action]

  return key ? t(key) : action
}

/// Per-server cron schedules and their tasks.
export function SchedulesTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const schedules = useList(["server", server.id, "schedules"], async () => {
    const { data } = await listServerSchedules({
      path: { id: server.id },
      throwOnError: true,
    })

    return data?.data ?? []
  })
  const taskTypes = useList(["task-types"], async () => {
    const { data } = await listTaskTypes({ throwOnError: true })

    return data?.data ?? []
  })
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const selected = (schedules.data ?? []).find(
    (schedule) => schedule.id === selectedId,
  )

  const [name, setName] = useText()
  const [minute, setMinute] = useText("0")
  const [hour, setHour] = useText("0")
  const [dayOfMonth, setDayOfMonth] = useText("*")
  const [month, setMonth] = useText("*")
  const [dayOfWeek, setDayOfWeek] = useText("*")
  const [timezone, setTimezone] = useText("UTC")
  const [taskAction, setTaskAction] = useText("power")
  const [taskPayload, setTaskPayload] = useText()
  const [taskOffset, setTaskOffset] = useText("0")
  const [importUrl, setImportUrl] = useText()
  const [exported, setExported] = useState("")
  const registeredTaskTypes = taskTypes.data ?? []
  const selectedTaskAction = registeredTaskTypes.some(
    (type) => type.action === taskAction,
  )
    ? taskAction
    : (registeredTaskTypes[0]?.action ?? taskAction)

  const invalidate = [["server", server.id, "schedules"]]
  const create = useAction(async () => {
    await createServerSchedule({
      path: { id: server.id },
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
  }, invalidate)
  const remove = useAction(
    (schedule: string) =>
      deleteServerSchedule({
        path: { id: server.id, schedule },
        throwOnError: true,
      }),
    invalidate,
  )
  const execute = useAction(
    (schedule: string) =>
      executeServerSchedule({
        path: { id: server.id, schedule },
        throwOnError: true,
      }),
    invalidate,
  )
  const toggleActive = useAction(
    (input: { schedule: string; active: boolean }) =>
      updateServerSchedule({
        path: { id: server.id, schedule: input.schedule },
        body: { active: !input.active },
        throwOnError: true,
      }),
    invalidate,
  )
  const exportSchedule = useAction(async (schedule: string) => {
    const { data } = await exportServerSchedule({
      path: { id: server.id, schedule },
      throwOnError: true,
    })
    setExported(JSON.stringify(data ?? {}, null, 2))
  }, invalidate)
  const importSchedule = useAction(async () => {
    await importServerSchedule({
      path: { id: server.id },
      body: { url: importUrl },
      throwOnError: true,
    })
  }, invalidate)
  const createTask = useAction(async () => {
    if (selectedId === null) {
      return
    }
    await createServerScheduleTask({
      path: { id: server.id, schedule: selectedId },
      body: {
        action: selectedTaskAction,
        payload: taskPayload,
        offset: Number(taskOffset),
      },
      throwOnError: true,
    })
  }, invalidate)
  const removeTask = useAction((task: string) => {
    if (selectedId === null) {
      return Promise.resolve()
    }
    return deleteServerScheduleTask({
      path: { id: server.id, schedule: selectedId, task },
      throwOnError: true,
    })
  }, invalidate)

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

  return (
    <div className="flex flex-col gap-4">
      <Section title={t("servers.schedules.title")} error={failure}>
        {access.can("schedule.create") ? (
          <FormRow
            submit={t("servers.schedules.create")}
            pending={create.isPending}
            onSubmit={() => create.mutate(undefined)}
          >
            <Field
              id="schedule-name"
              label={t("common.name")}
              value={name}
              onChange={setName}
              required
            />
            <Field
              id="schedule-minute"
              label={t("servers.schedules.minute")}
              value={minute}
              onChange={setMinute}
              required
            />
            <Field
              id="schedule-hour"
              label={t("servers.schedules.hour")}
              value={hour}
              onChange={setHour}
              required
            />
            <Field
              id="schedule-day"
              label={t("servers.schedules.dayOfMonth")}
              value={dayOfMonth}
              onChange={setDayOfMonth}
              required
            />
            <Field
              id="schedule-month"
              label={t("servers.schedules.month")}
              value={month}
              onChange={setMonth}
              required
            />
            <Field
              id="schedule-weekday"
              label={t("servers.schedules.dayOfWeek")}
              value={dayOfWeek}
              onChange={setDayOfWeek}
              required
            />
            <Field
              id="schedule-timezone"
              label={t("servers.schedules.timezone")}
              value={timezone}
              onChange={setTimezone}
              required
            />
          </FormRow>
        ) : null}
        <DataTable
          rows={schedules.data ?? []}
          rowKey={(row) => row.id}
          columns={[
            { header: t("common.name"), render: (row) => row.name },
            {
              header: t("servers.schedules.cron"),
              render: (row) =>
                `${row.minute} ${row.hour} ${row.day_of_month} ${row.month} ${row.day_of_week}`,
            },
            {
              header: t("servers.schedules.timezone"),
              render: (row) => row.timezone,
            },
            {
              header: t("servers.schedules.nextRun"),
              render: (row) => row.next_run_at,
            },
            {
              header: t("common.state"),
              render: (row) =>
                row.active ? t("common.active") : t("common.inactive"),
            },
            {
              header: "",
              render: (row) => (
                <span className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => setSelectedId(row.id)}
                  >
                    {t("servers.schedules.tasks")}
                  </Button>
                  {access.can("schedule.update") ? (
                    <>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={execute.isPending}
                        onClick={() => execute.mutate(row.id)}
                      >
                        {t("servers.schedules.runNow")}
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={toggleActive.isPending}
                        onClick={() =>
                          toggleActive.mutate({
                            schedule: row.id,
                            active: row.active,
                          })
                        }
                      >
                        {row.active ? t("common.disable") : t("common.enable")}
                      </Button>
                    </>
                  ) : null}
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={exportSchedule.isPending}
                    onClick={() => exportSchedule.mutate(row.id)}
                  >
                    {t("common.export")}
                  </Button>
                  {access.can("schedule.delete") ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
        {access.can("schedule.create") ? (
          <FormRow
            submit={t("servers.schedules.importFromUrl")}
            pending={importSchedule.isPending}
            onSubmit={() => importSchedule.mutate(undefined)}
          >
            <Field
              id="schedule-import-url"
              label={t("servers.schedules.documentUrl")}
              value={importUrl}
              onChange={setImportUrl}
              required
            />
          </FormRow>
        ) : null}
        {exported ? (
          <pre className="max-h-64 overflow-auto rounded-md bg-muted p-3 text-xs">
            {exported}
          </pre>
        ) : null}
      </Section>

      {selected ? (
        <Section
          title={t("servers.schedules.tasksFor", { name: selected.name })}
          error={createTask.error ?? removeTask.error}
        >
          {access.can("schedule.update") ? (
            <FormRow
              submit={t("servers.schedules.addTask")}
              pending={createTask.isPending}
              onSubmit={() => createTask.mutate(undefined)}
            >
              <div className="flex flex-col gap-1.5">
                <label
                  htmlFor="schedule-task-action"
                  className="text-sm font-medium"
                >
                  {t("common.action")}
                </label>
                <SelectInput
                  id="schedule-task-action"
                  value={selectedTaskAction}
                  onChange={setTaskAction}
                  className="w-44"
                >
                  {registeredTaskTypes.map((type) => (
                    <SelectOption key={type.action} value={type.action}>
                      {taskActionLabel(t, type.action)}
                      {type.extension ? ` (${type.extension})` : null}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
              <Field
                id="schedule-task-payload"
                label={t("servers.schedules.payload")}
                value={taskPayload}
                onChange={setTaskPayload}
              />
              <Field
                id="schedule-task-offset"
                label={t("servers.schedules.offsetSeconds")}
                type="number"
                value={taskOffset}
                onChange={setTaskOffset}
              />
            </FormRow>
          ) : null}
          <DataTable
            rows={selected.tasks}
            rowKey={(row) => row.id}
            empty={t("servers.schedules.noTasks")}
            columns={[
              {
                header: t("servers.schedules.sequence"),
                render: (row) => row.sequence,
              },
              { header: t("common.action"), render: (row) => row.action },
              {
                header: t("servers.schedules.payload"),
                render: (row) => row.payload,
              },
              {
                header: t("servers.schedules.offset"),
                render: (row) => row.offset,
              },
              {
                header: "",
                render: (row) =>
                  access.can("schedule.update") ? (
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={removeTask.isPending}
                      onClick={() => removeTask.mutate(row.id)}
                    >
                      {t("common.delete")}
                    </Button>
                  ) : null,
              },
            ]}
          />
        </Section>
      ) : null}
    </div>
  )
}
