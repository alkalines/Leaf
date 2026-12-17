import { listHooks, registerHook, unregisterHook } from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

/// Extension hooks registered at lifecycle points.
export function HooksSettings() {
  const hooks = useList(["platform", "hooks"], async () => {
    const { data } = await listHooks({
      query: { point: "pre_create_server" },
      throwOnError: true,
    })

    return data ?? []
  })
  const invalidate = [["platform", "hooks"]]
  const removeHook = useAction(
    (input: { point: string; extension: string }) =>
      unregisterHook({
        path: { point: input.point, extension: input.extension },
        throwOnError: true,
      }),
    invalidate,
  )
  const [hookPoint, setHookPoint] = useText("server_create")
  const [hookExtension, setHookExtension] = useText()
  const [hookPriority, setHookPriority] = useText("0")
  const registerHookAction = useAction(async () => {
    await registerHook({
      body: {
        point: hookPoint,
        extension: hookExtension,
        priority: Number(hookPriority),
      },
      throwOnError: true,
    })
  }, invalidate)

  return (
    <Section
      title="Hooks"
      error={hooks.error ?? registerHookAction.error ?? removeHook.error}
    >
      <FormRow
        submit="Register hook"
        pending={registerHookAction.isPending}
        onSubmit={() => registerHookAction.mutate(undefined)}
      >
        <Field
          id="hook-point"
          label="Point"
          value={hookPoint}
          onChange={setHookPoint}
          required
        />
        <Field
          id="hook-extension"
          label="Extension"
          value={hookExtension}
          onChange={setHookExtension}
          required
        />
        <Field
          id="hook-priority"
          label="Priority"
          type="number"
          value={hookPriority}
          onChange={setHookPriority}
          required
        />
      </FormRow>
      <DataTable
        rows={hooks.data ?? []}
        rowKey={(row, index) => `${row.point}-${row.extension}-${index}`}
        columns={[
          { header: "Point", render: (row) => row.point },
          { header: "Extension", render: (row) => row.extension },
          { header: "Priority", render: (row) => row.priority },
          {
            header: "",
            render: (row) => (
              <Button
                variant="destructive"
                size="sm"
                disabled={removeHook.isPending}
                onClick={() =>
                  removeHook.mutate({
                    point: row.point,
                    extension: row.extension,
                  })
                }
              >
                Unregister
              </Button>
            ),
          },
        ]}
      />
    </Section>
  )
}
