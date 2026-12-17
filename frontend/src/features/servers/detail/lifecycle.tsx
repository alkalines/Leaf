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
  resizeServer,
  setSelfShutdown,
  setServerHostname,
  setServerLock,
  setServerNotes,
  setServerRootPassword,
  suspendServer,
  unsuspendServer,
  upgradeServerPlan,
} from "@/client"
import { Button } from "@/components/ui/button"
import { Select, SelectItem } from "@/components/ui/select"
import {
  Field,
  FormRow,
  Section,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"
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

  const failure =
    rebuild.error ??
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
    unsuspend.error

  return (
    <div className="flex flex-col gap-4">
      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Section title="Rebuild" description="Reinstall the OS from a template.">
        <FormRow
          submit="Rebuild"
          pending={rebuild.isPending}
          onSubmit={() => rebuild.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <Select
              id="rebuild-template"
              value={templateName}
              onChange={(event) => setTemplateName(event.target.value)}
            >
              <SelectItem value="">Pick a template</SelectItem>
              {(templates.data ?? [])
                .filter((template) => template.enabled)
                .map((template) => (
                  <SelectItem key={template.id} value={template.name}>
                    {template.name}
                  </SelectItem>
                ))}
            </Select>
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
            <Select
              id="clone-node"
              value={cloneNode}
              onChange={(event) => setCloneNode(event.target.value)}
            >
              <SelectItem value="">Same node</SelectItem>
              {(nodes.data ?? []).map((node) => (
                <SelectItem key={node.id} value={node.id}>
                  {node.name}
                </SelectItem>
              ))}
            </Select>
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
            <Select
              id="upgrade-plan"
              value={planId}
              onChange={(event) => setPlanId(event.target.value)}
            >
              <SelectItem value="">Pick a plan</SelectItem>
              {(plans.data ?? []).map((plan) => (
                <SelectItem key={plan.id} value={plan.id}>
                  {plan.name}
                </SelectItem>
              ))}
            </Select>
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
                <Select
                  id="migrate-node"
                  value={targetNode}
                  onChange={(event) => setTargetNode(event.target.value)}
                >
                  <SelectItem value="">Pick a node</SelectItem>
                  {(nodes.data ?? []).map((node) => (
                    <SelectItem key={node.id} value={node.id}>
                      {node.name}
                    </SelectItem>
                  ))}
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Select
                  id="migrate-live"
                  value={live}
                  onChange={(event) => setLive(event.target.value)}
                >
                  <SelectItem value="false">Offline</SelectItem>
                  <SelectItem value="true">Live</SelectItem>
                </Select>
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
    </div>
  )
}
