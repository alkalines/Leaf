import type { ServerView } from "@/client"
import { disableRescue, enableRescue } from "@/client"
import { SettingsGroup } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Field, FormRow, useAction, useText } from "@/features/admin/kit"
import { keys } from "@/lib/api"

/// Rescue mode for a virtual machine.
export function RescuePanel({ server }: { server: ServerView }) {
  const invalidate = [keys.server(server.id), keys.servers]
  const [rescuePassword, setRescuePassword] = useText()
  const rescue = useAction(async () => {
    await enableRescue({
      path: { id: server.id },
      body: { password: rescuePassword },
      throwOnError: true,
    })
  }, invalidate)
  const unrescue = useAction(async () => {
    await disableRescue({ path: { id: server.id }, throwOnError: true })
  }, invalidate)

  return (
    <div className="flex flex-col gap-4">
      <SettingsGroup
        title="Rescue mode"
        surfaceClassName="flex flex-col gap-4 p-4"
        error={rescue.error ?? unrescue.error}
      >
        {server.rescue_enabled ? (
          <Button
            variant="outline"
            disabled={unrescue.isPending}
            onClick={() => unrescue.mutate(undefined)}
          >
            Disable rescue
          </Button>
        ) : (
          <FormRow
            submit="Enable rescue"
            pending={rescue.isPending}
            onSubmit={() => rescue.mutate(undefined)}
          >
            <Field
              id="rescue-password"
              label="Rescue password"
              type="password"
              value={rescuePassword}
              onChange={setRescuePassword}
              required
            />
          </FormRow>
        )}
      </SettingsGroup>
    </div>
  )
}
