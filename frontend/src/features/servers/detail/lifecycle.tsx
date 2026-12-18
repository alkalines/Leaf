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
import { useTranslation } from "@/lib/i18n"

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
  const { t } = useTranslation()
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

    return data?.data ?? []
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
            title={t("servers.lifecycle.reinstall")}
            description={t("servers.lifecycle.reinstallDesc")}
          >
            <FormRow
              submit={t("servers.lifecycle.reinstall")}
              pending={reinstall.isPending}
              onSubmit={() => reinstall.mutate(undefined)}
            >
              <p className="text-sm text-muted-foreground">
                {t("servers.lifecycle.reinstallHint")}
              </p>
            </FormRow>
          </Section>
        ) : (
          <Section
            title={t("servers.lifecycle.rebuild")}
            description={t("servers.lifecycle.rebuildDesc")}
          >
            <FormRow
              submit={t("servers.lifecycle.rebuild")}
              pending={rebuild.isPending}
              onSubmit={() => rebuild.mutate(undefined)}
            >
              <div className="flex flex-col gap-1.5">
                <SelectInput
                  id="rebuild-template"
                  value={templateName}
                  onChange={setTemplateName}
                >
                  <SelectOption value="">
                    {t("servers.lifecycle.pickTemplate")}
                  </SelectOption>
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
                label={t("servers.lifecycle.rootPassword")}
                type="password"
                value={rootPassword}
                onChange={setRootPassword}
                required
              />
              <Field
                id="rebuild-hostname"
                label={t("common.hostname")}
                value={hostname}
                onChange={setHostname}
              />
            </FormRow>
          </Section>
        )
      ) : null}

      {access.fullAccess ? (
        <>
          <Section
            title={t("servers.lifecycle.clone")}
            description={t("servers.lifecycle.cloneDesc")}
          >
            <FormRow
              submit={t("servers.lifecycle.clone")}
              pending={clone.isPending}
              onSubmit={() => clone.mutate(undefined)}
            >
              <Field
                id="clone-name"
                label={t("servers.lifecycle.newName")}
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
                  <SelectOption value="">
                    {t("servers.lifecycle.sameNode")}
                  </SelectOption>
                  {(nodes.data ?? []).map((node) => (
                    <SelectOption key={node.id} value={node.id}>
                      {node.name}
                    </SelectOption>
                  ))}
                </SelectInput>
              </div>
            </FormRow>
          </Section>

          <Section title={t("servers.lifecycle.rescue")}>
            {server.rescue_enabled ? (
              <Button
                variant="outline"
                disabled={unrescue.isPending}
                onClick={() => unrescue.mutate(undefined)}
              >
                {t("servers.lifecycle.disableRescue")}
              </Button>
            ) : (
              <FormRow
                submit={t("servers.lifecycle.enableRescue")}
                pending={rescue.isPending}
                onSubmit={() => rescue.mutate(undefined)}
              >
                <Field
                  id="rescue-password"
                  label={t("servers.lifecycle.rescuePassword")}
                  type="password"
                  value={rescuePassword}
                  onChange={setRescuePassword}
                  required
                />
              </FormRow>
            )}
          </Section>

          <Section title={t("servers.lifecycle.identity")}>
            <FormRow
              submit={t("servers.lifecycle.setHostname")}
              pending={setHost.isPending}
              onSubmit={() => setHost.mutate(undefined)}
            >
              <Field
                id="server-hostname"
                label={t("common.hostname")}
                value={hostname}
                onChange={setHostname}
                required
              />
            </FormRow>
            <FormRow
              submit={t("servers.lifecycle.setRootPassword")}
              pending={setRoot.isPending}
              onSubmit={() => setRoot.mutate(undefined)}
            >
              <Field
                id="server-root-password"
                label={t("servers.lifecycle.rootPassword")}
                type="password"
                value={rootPassword}
                onChange={setRootPassword}
                required
              />
            </FormRow>
            <FormRow
              submit={t("servers.lifecycle.saveNotes")}
              pending={saveNotes.isPending}
              onSubmit={() => saveNotes.mutate(undefined)}
            >
              <Field
                id="server-notes"
                label={t("servers.lifecycle.notes")}
                value={notes}
                onChange={setNotes}
              />
              <Field
                id="server-tags"
                label={t("servers.lifecycle.tags")}
                value={tags}
                onChange={setTags}
              />
            </FormRow>
          </Section>

          <Section
            title={t("servers.lifecycle.resize")}
            description={t("servers.lifecycle.resizeDesc")}
          >
            <FormRow
              submit={t("servers.lifecycle.resize")}
              pending={resize.isPending}
              onSubmit={() => resize.mutate(undefined)}
            >
              <Field
                id="resize-cores"
                label={t("common.cores")}
                type="number"
                value={resizeCores}
                onChange={setResizeCores}
                required
              />
              <Field
                id="resize-memory"
                label={t("servers.lifecycle.memoryMb")}
                type="number"
                value={resizeMemory}
                onChange={setResizeMemory}
                required
              />
              <Field
                id="resize-disk"
                label={t("servers.lifecycle.diskGb")}
                type="number"
                value={resizeDisk}
                onChange={setResizeDisk}
                required
              />
            </FormRow>
            <FormRow
              submit={t("servers.lifecycle.upgradePlan")}
              pending={upgrade.isPending}
              onSubmit={() => upgrade.mutate(undefined)}
            >
              <div className="flex flex-col gap-1.5">
                <SelectInput
                  id="upgrade-plan"
                  value={planId}
                  onChange={setPlanId}
                >
                  <SelectOption value="">
                    {t("servers.lifecycle.pickPlan")}
                  </SelectOption>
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
              <Section title={t("servers.lifecycle.migration")}>
                <FormRow
                  submit={t("servers.lifecycle.migrate")}
                  pending={migrate.isPending}
                  onSubmit={() => migrate.mutate(undefined)}
                >
                  <div className="flex flex-col gap-1.5">
                    <SelectInput
                      id="migrate-node"
                      value={targetNode}
                      onChange={setTargetNode}
                    >
                      <SelectOption value="">
                        {t("servers.transfers.pickNode")}
                      </SelectOption>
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
                      <SelectOption value="false">
                        {t("servers.lifecycle.offline")}
                      </SelectOption>
                      <SelectOption value="true">
                        {t("servers.lifecycle.live")}
                      </SelectOption>
                    </SelectInput>
                  </div>
                </FormRow>
              </Section>

              <Section title={t("servers.lifecycle.lockAndSuspension")}>
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    disabled={lock.isPending}
                    onClick={() => lock.mutate(undefined)}
                  >
                    {server.locked
                      ? t("servers.lifecycle.unlock")
                      : t("servers.lifecycle.lock")}
                  </Button>
                  {server.suspended ? (
                    <Button
                      variant="outline"
                      disabled={unsuspend.isPending}
                      onClick={() => unsuspend.mutate(undefined)}
                    >
                      {t("servers.lifecycle.unsuspend")}
                    </Button>
                  ) : (
                    <Button
                      variant="destructive"
                      disabled={suspend.isPending}
                      onClick={() => suspend.mutate(undefined)}
                    >
                      {t("servers.lifecycle.suspend")}
                    </Button>
                  )}
                </div>
              </Section>

              <Section
                title={t("servers.lifecycle.ownership")}
                description={t("servers.lifecycle.currentOwner", {
                  type: server.owner_type,
                  id: server.owner_id,
                })}
              >
                <FormRow
                  submit={t("servers.lifecycle.transfer")}
                  pending={transfer.isPending}
                  onSubmit={() => transfer.mutate(undefined)}
                >
                  <div className="flex flex-col gap-1.5">
                    <SelectInput
                      id="transfer-owner-type"
                      value={ownerType}
                      onChange={setOwnerType}
                      ariaLabel={t("servers.lifecycle.ownerType")}
                    >
                      <SelectOption value="user">
                        {t("servers.lifecycle.user")}
                      </SelectOption>
                      <SelectOption value="organization">
                        {t("servers.lifecycle.organization")}
                      </SelectOption>
                    </SelectInput>
                  </div>
                  <Field
                    id="transfer-owner-id"
                    label={t("servers.lifecycle.newOwnerId")}
                    value={ownerId}
                    onChange={setOwnerId}
                    required
                  />
                </FormRow>
              </Section>
            </>
          ) : null}

          <Section
            title={t("servers.lifecycle.selfShutdown")}
            description={t("servers.lifecycle.selfShutdownDesc")}
          >
            <FormRow
              submit={t("servers.lifecycle.saveSelfShutdown")}
              pending={shutdown.isPending}
              onSubmit={() => shutdown.mutate(undefined)}
            >
              <Field
                id="shutdown-hour"
                label={t("servers.lifecycle.hourUtc")}
                type="number"
                value={shutdownHour}
                onChange={setShutdownHour}
                required
              />
              <Field
                id="shutdown-minute"
                label={t("servers.lifecycle.minute")}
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
