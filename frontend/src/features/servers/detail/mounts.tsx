import type { ServerView } from "@/client"
import {
  attachServerMount,
  detachServerMount,
  listServerMounts,
} from "@/client"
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
import { useServerAccess } from "@/features/servers/access"

/// Mounts attached to one server.
export function MountsTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const [mountId, setMountId] = useText()
  const mounts = useList(["server", server.id, "mounts"], async () => {
    const { data } = await listServerMounts({
      path: { id: server.id },
      throwOnError: true,
    })

    return data ?? []
  })
  const invalidate = [["server", server.id, "mounts"]]
  const attach = useAction(async () => {
    await attachServerMount({
      path: { id: server.id },
      body: { mount_id: mountId.trim() },
      throwOnError: true,
    })
  }, invalidate)
  const detach = useAction(
    (mount: string) =>
      detachServerMount({
        path: { id: server.id, mount_id: mount },
        throwOnError: true,
      }),
    invalidate,
  )

  return (
    <Section
      title="Mounts"
      error={mounts.error ?? attach.error ?? detach.error}
    >
      {access.can("mount.update") ? (
        <FormRow
          submit="Attach mount"
          pending={attach.isPending}
          onSubmit={() => attach.mutate(undefined)}
        >
          <Field
            id="server-mount-id"
            label="Mount id"
            value={mountId}
            onChange={setMountId}
            required
          />
        </FormRow>
      ) : null}
      <DataTable
        rows={mounts.data ?? []}
        rowKey={(row) => row.id}
        empty="No mounts attached."
        columns={[
          { header: "Name", render: (row) => row.name },
          {
            header: "Paths",
            render: (row) => `${row.source} → ${row.target}`,
          },
          {
            header: "Flags",
            render: (row) => (row.read_only ? "read-only" : "read-write"),
          },
          {
            header: "",
            render: (row) =>
              access.can("mount.update") ? (
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={detach.isPending}
                  onClick={() => detach.mutate(row.id)}
                >
                  Detach
                </Button>
              ) : null,
          },
        ]}
      />
    </Section>
  )
}
