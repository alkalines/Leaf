import { useState } from "react"
import type { ServerView } from "@/client"
import {
  cloneServer,
  disableRescue,
  enableRescue,
  listPlacement,
  listTemplates,
  listVpsPlans,
  migrateServer,
  rebuildServer,
  reinstallServer,
  resizeServer,
  setSelfShutdown,
  setServerHostname,
  setServerLock,
  setServerNotes,
  setServerRootPassword,
  suspendServer,
  transferServer,
  unsuspendServer,
  upgradeServerPlan,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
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
import { errorMessage } from "@/features/sessions/hooks"
import { keys } from "@/lib/api"

/// Lifecycle operations on a server: rebuild, clone, rescue, lock, hostname,
/// root password, notes, tags, resize, plan upgrade, migration, self-shutdown,
/// and suspension.
export function LifecycleTab({
  server,
  canAdmin,
}: {
  server: ServerView
  canAdmin: boolean
}) {
  const access = useServerAccess()
  const serverKey = keys.server(server.id)
  const invalidate = [serverKey, keys.servers]

  const templates = useList(["resource", "templates"], async () => {
    const { data } = await listTemplates({ throwOnError: true })

    return data?.data ?? []
  })
  const plans = useList(["resource", "vps-plans"], async () => {
    const { data } = await listVpsPlans({ throwOnError: true })

    return data?.data ?? []
  })
  const nodes = useList(keys.placement, async () => {
    const { data } = await listPlacement({ throwOnError: true })

    return data ?? []
  })

  const [templateName, setTemplateName] = useText()
  const [rootPassword, setRootPassword] = useText()
  const [hostname, setHostname] = useText()
  const [cloneName, setCloneName] = useText()
  const [cloneNode, setCloneNode] = useState("")
  const [rescuePassword, setRescuePassword] = useText()
  const [resizeCores, setResizeCores] = useText(String(server.cores))
  const [resizeMemory, setResizeMemory] = useText(String(server.memory_mb))
  const [resizeDisk, setResizeDisk] = useText(String(server.disk_gb))
  const [planId, setPlanId] = useState("")
  const [targetNode, setTargetNode] = useState("")
  const [live, setLive] = useState("false")
  const [shutdownHour, setShutdownHour] = useText("0")
  const [shutdownMinute, setShutdownMinute] = useText("0")
  const [notes, setNotes] = useText(server.notes)
  const [tags, setTags] = useText(server.tags.join(", "))
  const [ownerType, setOwnerType] = useState("user")
  const [ownerId, setOwnerId] = useText()

  const rebuild = useAction(async () => {
    await rebuildServer({
      path: { id: server.id },
      body: {
        template: templateName,
        root_password: rootPassword,
        hostname: hostname === "" ? null : hostname,
      },
      throwOnError: true,
    })
  }, invalidate)
  const reinstall = useAction(async () => {
    await reinstallServer({
      path: { id: server.id },
      throwOnError: true,
    })
  }, invalidate)
  const clone = useAction(async () => {
    await cloneServer({
      path: { id: server.id },
      body: {
        name: cloneName,
        include_disks: true,
        target_node: cloneNode === "" ? null : cloneNode,
      },
      throwOnError: true,
    })
  }, invalidate)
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
  const lock = useAction(async () => {
    await setServerLock({
      path: { id: server.id },
      body: { locked: !server.locked },
      throwOnError: true,
    })
  }, invalidate)
  const setHost = useAction(async () => {
    await setServerHostname({
      path: { id: server.id },
      body: { hostname },
      throwOnError: true,
    })
  }, invalidate)
  const setRoot = useAction(async () => {
    await setServerRootPassword({
      path: { id: server.id },
      body: { root_password: rootPassword },
      throwOnError: true,
    })
  }, invalidate)
  const saveNotes = useAction(async () => {
    await setServerNotes({
      path: { id: server.id },
      body: {
        notes,
        tags: tags
          .split(",")
          .map((value) => value.trim())
          .filter((value) => value !== ""),
      },
      throwOnError: true,
    })
  }, invalidate)
  const resize = useAction(async () => {
    await resizeServer({
      path: { id: server.id },
      body: {
        cores: Number(resizeCores),
        memory_mb: Number(resizeMemory),
        disk_gb: Number(resizeDisk),
      },
      throwOnError: true,
    })
  }, invalidate)
  const upgrade = useAction(async () => {
    await upgradeServerPlan({
      path: { id: server.id },
      body: {
        plan_id: planId,
        cores: Number(resizeCores),
        memory_mb: Number(resizeMemory),
        disk_gb: Number(resizeDisk),
      },
      throwOnError: true,
    })
  }, invalidate)
  const migrate = useAction(async () => {
    await migrateServer({
      path: { id: server.id },
      body: { target_node: targetNode, live: live === "true" },
      throwOnError: true,
    })
  }, invalidate)
  const shutdown = useAction(async () => {
    await setSelfShutdown({
      path: { id: server.id },
      body: {
        hour: Number(shutdownHour),
        minute: Number(shutdownMinute),
      },
      throwOnError: true,
    })
  }, invalidate)
  const suspend = useAction(async () => {
    await suspendServer({ path: { id: server.id }, throwOnError: true })
  }, invalidate)
  const unsuspend = useAction(async () => {
    await unsuspendServer({ path: { id: server.id }, throwOnError: true })
  }, invalidate)
  const transfer = useAction(async () => {
    await transferServer({
      path: { id: server.id },
      body: { owner_type: ownerType, owner_id: ownerId },
      throwOnError: true,
    })
  }, invalidate)

  const failure =
    rebuild.error ??
    reinstall.error ??
    clone.error ??
    rescue.error ??
    unrescue.error ??
    lock.error ??
    setHost.error ??
    setRoot.error ??
    saveNotes.error ??
    resize.error ??
    upgrade.error ??
    migrate.error ??
    shutdown.error ??
    suspend.error ??
    unsuspend.error ??
    transfer.error

  return (
    <div className="flex flex-col gap-4">
      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {access.can("settings.reinstall") ? (
        server.kind === "game" ? (
          <Section
            title="Reinstall"
            description="Rerun the install script for this game server."
          >
            <FormRow
              submit="Reinstall"
              pending={reinstall.isPending}
              onSubmit={() => reinstall.mutate(undefined)}
            >
              <p className="text-sm text-muted-foreground">
                Reruns the egg install script on the node.
              </p>
            </FormRow>
          </Section>
        ) : (
          <Section
            title="Rebuild"
            description="Reinstall the OS from a template."
          >
            <FormRow
              submit="Rebuild"
              pending={rebuild.isPending}
              onSubmit={() => rebuild.mutate(undefined)}
            >
              <div className="flex flex-col gap-1.5">
                <SelectInput
                  id="rebuild-template"
                  value={templateName}
                  onChange={setTemplateName}
                >
                  <SelectOption value="">Pick a template</SelectOption>
                  {(templates.data ?? [])
                    .filter((template) => template.enabled)
                    .map((template) => (
                      <SelectOption key={template.id} value={template.name}>
                        {template.name}
                      </SelectOption>
                    ))}
                </SelectInput>
              </div>
              <Field
                id="rebuild-password"
                label="Root password"
                type="password"
                value={rootPassword}
                onChange={setRootPassword}
                required
              />
              <Field
                id="rebuild-hostname"
                label="Hostname"
                value={hostname}
                onChange={setHostname}
              />
            </FormRow>
          </Section>
        )
      ) : null}

      {access.fullAccess ? (
        <>
          <Section title="Clone" description="Copy the server into a new one.">
            <FormRow
              submit="Clone"
              pending={clone.isPending}
              onSubmit={() => clone.mutate(undefined)}
            >
              <Field
                id="clone-name"
                label="New name"
                value={cloneName}
                onChange={setCloneName}
                required
              />
              <div className="flex flex-col gap-1.5">
                <SelectInput
                  id="clone-node"
                  value={cloneNode}
                  onChange={setCloneNode}
                >
                  <SelectOption value="">Same node</SelectOption>
                  {(nodes.data ?? []).map((node) => (
                    <SelectOption key={node.id} value={node.id}>
                      {node.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
            </FormRow>
          </Section>

          <Section title="Rescue mode">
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
          </Section>

          <Section title="Identity">
            <FormRow
              submit="Set hostname"
              pending={setHost.isPending}
              onSubmit={() => setHost.mutate(undefined)}
            >
              <Field
                id="server-hostname"
                label="Hostname"
                value={hostname}
                onChange={setHostname}
                required
              />
            </FormRow>
            <FormRow
              submit="Set root password"
              pending={setRoot.isPending}
              onSubmit={() => setRoot.mutate(undefined)}
            >
              <Field
                id="server-root-password"
                label="Root password"
                type="password"
                value={rootPassword}
                onChange={setRootPassword}
                required
              />
            </FormRow>
            <FormRow
              submit="Save notes"
              pending={saveNotes.isPending}
              onSubmit={() => saveNotes.mutate(undefined)}
            >
              <Field
                id="server-notes"
                label="Notes"
                value={notes}
                onChange={setNotes}
              />
              <Field
                id="server-tags"
                label="Tags (comma separated)"
                value={tags}
                onChange={setTags}
              />
            </FormRow>
          </Section>

          <Section title="Resize" description="Scale CPU, memory, and disk.">
            <FormRow
              submit="Resize"
              pending={resize.isPending}
              onSubmit={() => resize.mutate(undefined)}
            >
              <Field
                id="resize-cores"
                label="Cores"
                type="number"
                value={resizeCores}
                onChange={setResizeCores}
                required
              />
              <Field
                id="resize-memory"
                label="Memory MB"
                type="number"
                value={resizeMemory}
                onChange={setResizeMemory}
                required
              />
              <Field
                id="resize-disk"
                label="Disk GB"
                type="number"
                value={resizeDisk}
                onChange={setResizeDisk}
                required
              />
            </FormRow>
            <FormRow
              submit="Upgrade plan"
              pending={upgrade.isPending}
              onSubmit={() => upgrade.mutate(undefined)}
            >
              <div className="flex flex-col gap-1.5">
                <SelectInput
                  id="upgrade-plan"
                  value={planId}
                  onChange={setPlanId}
                >
                  <SelectOption value="">Pick a plan</SelectOption>
                  {(plans.data ?? []).map((plan) => (
                    <SelectOption key={plan.id} value={plan.id}>
                      {plan.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
            </FormRow>
          </Section>

          {canAdmin ? (
            <>
              <Section title="Migration">
                <FormRow
                  submit="Migrate"
                  pending={migrate.isPending}
                  onSubmit={() => migrate.mutate(undefined)}
                >
                  <div className="flex flex-col gap-1.5">
                    <SelectInput
                      id="migrate-node"
                      value={targetNode}
                      onChange={setTargetNode}
                    >
                      <SelectOption value="">Pick a node</SelectOption>
                      {(nodes.data ?? []).map((node) => (
                        <SelectOption key={node.id} value={node.id}>
                          {node.name}
                        </SelectOption>
                      ))}
                    </SelectInput>
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <SelectInput
                      id="migrate-live"
                      value={live}
                      onChange={setLive}
                    >
                      <SelectOption value="false">Offline</SelectOption>
                      <SelectOption value="true">Live</SelectOption>
                    </SelectInput>
                  </div>
                </FormRow>
              </Section>

              <Section title="Lock and suspension">
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    disabled={lock.isPending}
                    onClick={() => lock.mutate(undefined)}
                  >
                    {server.locked ? "Unlock" : "Lock"}
                  </Button>
                  {server.suspended ? (
                    <Button
                      variant="outline"
                      disabled={unsuspend.isPending}
                      onClick={() => unsuspend.mutate(undefined)}
                    >
                      Unsuspend
                    </Button>
                  ) : (
                    <Button
                      variant="destructive"
                      disabled={suspend.isPending}
                      onClick={() => suspend.mutate(undefined)}
                    >
                      Suspend
                    </Button>
                  )}
                </div>
              </Section>

              <Section
                title="Ownership"
                description={`Current owner: ${server.owner_type} ${server.owner_id}`}
              >
                <FormRow
                  submit="Transfer"
                  pending={transfer.isPending}
                  onSubmit={() => transfer.mutate(undefined)}
                >
                  <div className="flex flex-col gap-1.5">
                    <SelectInput
                      id="transfer-owner-type"
                      value={ownerType}
                      onChange={setOwnerType}
                      ariaLabel="Owner type"
                    >
                      <SelectOption value="user">User</SelectOption>
                      <SelectOption value="organization">
                        Organization
                      </SelectOption>
                    </SelectInput>
                  </div>
                  <Field
                    id="transfer-owner-id"
                    label="New owner id"
                    value={ownerId}
                    onChange={setOwnerId}
                    required
                  />
                </FormRow>
              </Section>
            </>
          ) : null}

          <Section
            title="Self-shutdown"
            description="Power off at a configured UTC time."
          >
            <FormRow
              submit="Save self-shutdown"
              pending={shutdown.isPending}
              onSubmit={() => shutdown.mutate(undefined)}
            >
              <Field
                id="shutdown-hour"
                label="Hour (UTC)"
                type="number"
                value={shutdownHour}
                onChange={setShutdownHour}
                required
              />
              <Field
                id="shutdown-minute"
                label="Minute"
                type="number"
                value={shutdownMinute}
                onChange={setShutdownMinute}
                required
              />
            </FormRow>
          </Section>
        </>
      ) : null}
    </div>
  )
}
