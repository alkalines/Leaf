import { createFileRoute } from "@tanstack/react-router"
import { useState } from "react"
import {
  applyPanelUpdate,
  backupPanelDatabase,
  checkPanelUpdate,
  getCloudSetup,
  getLicense,
  getPanelCertificate,
  getPanelHostname,
  getPanelInfo,
  getPanelOperations,
  getPanelUpdateStatus,
  issuePanelCertificate,
  repairPanelDatabase,
  restartPanelServices,
  restorePanelDatabase,
  saveCloudSetup,
  saveLicense,
  searchPanel,
  setMaintenance,
  setPanelHostname,
  setUpdateRunning,
} from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import { requireAdminPermission } from "@/components/admin/guard"
import { isRootAdmin } from "@/components/admin/permissions"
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
import { useSession } from "@/features/sessions/hooks"
import { useTranslation } from "@/lib/i18n"

export const Route = createFileRoute("/_app/admin/panel")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, [
      "panel view",
      "panel update",
      "settings view",
      "settings list",
    ])
  },
  component: PanelScreen,
})

function PanelScreen() {
  const { t } = useTranslation()
  const session = useSession()
  const root = session.data ? isRootAdmin(session.data) : false
  const hostname = useList(["panel", "hostname"], async () => {
    const { data } = await getPanelHostname({ throwOnError: true })

    return data ? [data] : []
  })
  const info = useList(["panel", "info"], async () => {
    const { data } = await getPanelInfo({ throwOnError: true })

    return data ? [data] : []
  })
  const operations = useList(["panel", "operations"], async () => {
    const { data } = await getPanelOperations({ throwOnError: true })

    return data ? [data] : []
  })
  const updateStatus = useList(
    ["panel", "update-status"],
    async () => {
      const { data } = await getPanelUpdateStatus({ throwOnError: true })

      return data ? [data] : []
    },
    root,
  )
  const certificate = useList(["panel", "certificate"], async () => {
    try {
      const { data } = await getPanelCertificate({ throwOnError: true })

      return data ? [data] : []
    } catch {
      return []
    }
  })
  const license = useList(["panel", "license"], async () => {
    const { data } = await getLicense({ throwOnError: true })

    return data ? [data] : []
  })
  const cloud = useList(["panel", "cloud"], async () => {
    try {
      const { data } = await getCloudSetup({ throwOnError: true })

      return data ? [data] : []
    } catch {
      return []
    }
  })

  const invalidate = [
    ["panel", "hostname"],
    ["panel", "info"],
    ["panel", "operations"],
    ["panel", "certificate"],
    ["panel", "license"],
    ["panel", "cloud"],
    ["panel", "update-status"],
  ]

  const [hostnameValue, setHostnameValue] = useText(
    hostname.data?.[0]?.hostname ?? "",
  )
  const saveHostname = useAction(async () => {
    await setPanelHostname({
      body: { hostname: hostnameValue },
      throwOnError: true,
    })
  }, invalidate)

  const current = operations.data?.[0]
  const updateStatusRecord = updateStatus.data?.[0]
  const updateEntryEnabled =
    updateStatusRecord?.dashboard_entry_enabled ??
    current?.update_entry_enabled ??
    true
  const toggleMaintenance = useAction(async () => {
    await setMaintenance({
      body: { enabled: !(current?.maintenance ?? false) },
      throwOnError: true,
    })
  }, invalidate)
  const toggleUpdate = useAction(async () => {
    await setUpdateRunning({
      body: { running: !(current?.update_running ?? false) },
      throwOnError: true,
    })
  }, invalidate)

  const [updateAvailable, setUpdateAvailable] = useState<string | null>(null)
  const checkUpdate = useAction(async () => {
    const { data } = await checkPanelUpdate({ throwOnError: true })
    setUpdateAvailable(
      data?.available
        ? (data.version ?? t("admin.panel.available"))
        : t("admin.panel.upToDate"),
    )
  }, invalidate)
  const applyUpdate = useAction(async () => {
    await applyPanelUpdate({ body: {}, throwOnError: true })
  }, invalidate)

  const restartServices = useAction(async () => {
    await restartPanelServices({ throwOnError: true })
  }, invalidate)

  const [certDomain, setCertDomain] = useText()
  const [certLetsEncrypt, setCertLetsEncrypt] = useState("false")
  const issueCert = useAction(async () => {
    await issuePanelCertificate({
      body: { domain: certDomain, lets_encrypt: certLetsEncrypt === "true" },
      throwOnError: true,
    })
  }, invalidate)

  const [backupLocation, setBackupLocation] = useState("")
  const [restoreContent, setRestoreContent] = useText()
  const [restoreConfirmOpen, setRestoreConfirmOpen] = useState(false)
  const backupDb = useAction(async () => {
    const { data } = await backupPanelDatabase({ throwOnError: true })
    setBackupLocation(data?.location ?? "")
    setRestoreContent(data?.content_base64 ?? "")
  }, invalidate)
  const restoreDb = useAction(async () => {
    await restorePanelDatabase({
      body: { content_base64: restoreContent, confirm: true },
      throwOnError: true,
    })
  }, invalidate)
  const repairDb = useAction(async () => {
    await repairPanelDatabase({ throwOnError: true })
  }, invalidate)

  const [searchQuery, setSearchQuery] = useText()
  const [hits, setHits] = useState<
    { kind: string; id: string; label: string }[]
  >([])
  const runSearch = useAction(async () => {
    const { data } = await searchPanel({
      query: { q: searchQuery },
      throwOnError: true,
    })
    setHits(data?.data ?? [])
  }, invalidate)

  const [licenseValid, setLicenseValid] = useState("true")
  const [licenseExpiry, setLicenseExpiry] = useText()
  const saveLicenseAction = useAction(async () => {
    await saveLicense({
      body: {
        valid: licenseValid === "true",
        expires_at: licenseExpiry === "" ? null : licenseExpiry,
        limits: {},
      },
      throwOnError: true,
    })
  }, invalidate)

  const [cloudRegion, setCloudRegion] = useText()
  const [cloudGroup, setCloudGroup] = useText()
  const saveCloud = useAction(async () => {
    await saveCloudSetup({
      body: {
        region: cloudRegion,
        node_group: cloudGroup,
        default_template_ids: [],
      },
      throwOnError: true,
    })
  }, invalidate)

  const host = info.data?.[0]
  const cert = certificate.data?.[0]
  const licenseRecord = license.data?.[0]
  const cloudRecord = cloud.data?.[0]

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title={t("admin.panel.title")}
        description={t("admin.panel.description")}
      />

      <Section
        title={t("admin.panel.hostname")}
        error={hostname.error ?? saveHostname.error}
      >
        <p className="text-sm text-muted-foreground">
          {t("admin.panel.current", {
            value: hostname.data?.[0]?.hostname ?? t("common.unknown"),
          })}
        </p>
        <FormRow
          submit={t("admin.panel.saveHostname")}
          pending={saveHostname.isPending}
          onSubmit={() => saveHostname.mutate(undefined)}
        >
          <Field
            id="panel-hostname"
            label={t("admin.panel.hostname")}
            value={hostnameValue}
            onChange={setHostnameValue}
            required
          />
        </FormRow>
      </Section>

      <Section title={t("admin.panel.information")} error={info.error}>
        {host ? (
          <div className="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
            <p>
              {t("admin.panel.os")}: {host.os}
            </p>
            <p>
              {t("admin.panel.cpu")}: {host.cpu_model}
            </p>
            <p>
              {t("admin.panel.cores")}: {host.cpu_count}
            </p>
            <p>
              {t("admin.panel.memory")}: {host.memory_total_mb} MB
            </p>
            <p>
              {t("admin.panel.disk")}: {host.disk_total_gb} GB
            </p>
            <p>
              {t("admin.panel.panelVersion")}: {host.panel_version}
            </p>
            <p>
              {t("admin.panel.agentVersion")}: {host.agent_version}
            </p>
            <p>
              {t("admin.panel.nodeVersion")}: {host.node_version}
            </p>
          </div>
        ) : null}
        <Button
          variant="outline"
          size="sm"
          disabled={restartServices.isPending}
          onClick={() => restartServices.mutate(undefined)}
        >
          {t("admin.panel.restartServices")}
        </Button>
      </Section>

      <Section
        title={t("admin.panel.operations")}
        error={
          toggleMaintenance.error ??
          toggleUpdate.error ??
          checkUpdate.error ??
          applyUpdate.error ??
          updateStatus.error
        }
      >
        {current ? (
          <p className="text-sm text-muted-foreground">
            {t("admin.panel.maintenance")}{" "}
            <Badge variant={current.maintenance ? "secondary" : "outline"}>
              {current.maintenance ? t("admin.panel.on") : t("admin.panel.off")}
            </Badge>
            {updateEntryEnabled ? (
              <>
                {" "}
                {t("admin.panel.updateRunning")}{" "}
                <Badge
                  variant={current.update_running ? "secondary" : "outline"}
                >
                  {current.update_running ? t("common.yes") : t("common.no")}
                </Badge>
              </>
            ) : null}
          </p>
        ) : null}
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={toggleMaintenance.isPending}
            onClick={() => toggleMaintenance.mutate(undefined)}
          >
            {current?.maintenance
              ? t("admin.panel.disableMaintenance")
              : t("admin.panel.enableMaintenance")}
          </Button>
          {updateEntryEnabled ? (
            <>
              <Button
                variant="outline"
                size="sm"
                disabled={toggleUpdate.isPending}
                onClick={() => toggleUpdate.mutate(undefined)}
              >
                {current?.update_running
                  ? t("admin.panel.finishUpdate")
                  : t("admin.panel.startUpdate")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={checkUpdate.isPending}
                onClick={() => checkUpdate.mutate(undefined)}
              >
                {t("admin.panel.checkUpdate")}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={applyUpdate.isPending}
                onClick={() => applyUpdate.mutate(undefined)}
              >
                {t("admin.panel.applyUpdate")}
              </Button>
            </>
          ) : null}
        </div>
        {updateEntryEnabled && updateAvailable ? (
          <p className="text-sm text-muted-foreground">{updateAvailable}</p>
        ) : null}
        {updateEntryEnabled && updateStatusRecord ? (
          <div className="flex flex-col gap-2 text-sm">
            <p className="text-muted-foreground">
              {t("admin.panel.updateLine", {
                state: updateStatusRecord.state ?? t("admin.panel.idle"),
                current: updateStatusRecord.current_version,
              })}
              {updateStatusRecord.target_version
                ? t("admin.panel.updateTarget", {
                    target: updateStatusRecord.target_version,
                  })
                : ""}
            </p>
            {updateStatusRecord.steps.length > 0 ? (
              <ul className="flex flex-col gap-1">
                {updateStatusRecord.steps.map((step) => (
                  <li key={step.step} className="flex items-center gap-2">
                    <Badge
                      variant={
                        step.state === "failed"
                          ? "destructive"
                          : step.state === "running"
                            ? "secondary"
                            : "outline"
                      }
                    >
                      {step.state}
                    </Badge>
                    <span>{step.step}</span>
                    {step.reason ? (
                      <span className="text-muted-foreground">
                        {step.reason}
                      </span>
                    ) : null}
                  </li>
                ))}
              </ul>
            ) : null}
            {updateStatusRecord.failed_step ? (
              <p className="text-destructive">
                {t("admin.panel.failedAt", {
                  step: updateStatusRecord.failed_step,
                })}
                {updateStatusRecord.reason
                  ? `: ${updateStatusRecord.reason}`
                  : ""}
              </p>
            ) : null}
          </div>
        ) : null}
      </Section>

      <Section
        title={t("admin.panel.tlsCertificate")}
        error={certificate.error ?? issueCert.error}
      >
        {cert ? (
          <p className="text-sm text-muted-foreground">
            {cert.domain} · {cert.issuer} ·{" "}
            {t("admin.panel.expires", { time: cert.expires_at })}
            {cert.self_signed ? t("admin.panel.selfSignedSuffix") : ""}
          </p>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("admin.panel.noCertificate")}
          </p>
        )}
        <FormRow
          submit={t("admin.panel.issueCertificate")}
          pending={issueCert.isPending}
          onSubmit={() => issueCert.mutate(undefined)}
        >
          <Field
            id="cert-domain"
            label={t("common.domain")}
            value={certDomain}
            onChange={setCertDomain}
            required
          />
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="cert-lets-encrypt"
              value={certLetsEncrypt}
              onChange={setCertLetsEncrypt}
            >
              <SelectOption value="false">
                {t("admin.panel.selfSigned")}
              </SelectOption>
              <SelectOption value="true">
                {t("admin.panel.letsEncrypt")}
              </SelectOption>
            </SelectInput>
          </div>
        </FormRow>
      </Section>

      <Section
        title={t("admin.panel.databaseTools")}
        error={backupDb.error ?? restoreDb.error ?? repairDb.error}
      >
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={backupDb.isPending}
            onClick={() => backupDb.mutate(undefined)}
          >
            {t("admin.panel.backupDatabase")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            disabled={repairDb.isPending}
            onClick={() => repairDb.mutate(undefined)}
          >
            {t("admin.panel.repairDatabase")}
          </Button>
        </div>
        {backupLocation !== "" ? (
          <p className="text-xs break-all text-muted-foreground">
            {t("admin.panel.backupLocation")}: {backupLocation}
          </p>
        ) : null}
        <FormRow
          submit={t("admin.panel.restoreDatabase")}
          pending={restoreDb.isPending}
          onSubmit={() => setRestoreConfirmOpen(true)}
        >
          <Field
            id="restore-content"
            label={t("admin.panel.backupContent")}
            value={restoreContent}
            onChange={setRestoreContent}
            required
          />
        </FormRow>
        <AlertDialog
          open={restoreConfirmOpen}
          onOpenChange={setRestoreConfirmOpen}
        >
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>
                {t("admin.panel.restoreConfirmTitle")}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {t("admin.panel.restoreConfirmDescription")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                disabled={restoreDb.isPending}
                onClick={() => {
                  setRestoreConfirmOpen(false)
                  restoreDb.mutate(undefined)
                }}
              >
                {t("admin.panel.restoreDatabase")}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </Section>

      <Section title={t("admin.panel.search")} error={runSearch.error}>
        <FormRow
          submit={t("admin.panel.search")}
          pending={runSearch.isPending}
          onSubmit={() => runSearch.mutate(undefined)}
        >
          <Field
            id="panel-search"
            label={t("admin.panel.query")}
            value={searchQuery}
            onChange={setSearchQuery}
          />
        </FormRow>
        <DataTable
          rows={hits}
          rowKey={(row) => `${row.kind}-${row.id}`}
          columns={[
            { header: t("common.kind"), render: (row) => row.kind },
            { header: t("admin.panel.label"), render: (row) => row.label },
          ]}
        />
      </Section>

      <Section
        title={t("admin.panel.license")}
        error={license.error ?? saveLicenseAction.error}
      >
        {licenseRecord ? (
          <p className="text-sm text-muted-foreground">
            {licenseRecord.valid
              ? t("admin.panel.valid")
              : t("admin.panel.invalid")}
            {licenseRecord.expires_at
              ? ` · ${t("admin.panel.expires", { time: licenseRecord.expires_at })}`
              : ""}
            {licenseRecord.warning ? ` · ${licenseRecord.warning}` : ""}
          </p>
        ) : null}
        <FormRow
          submit={t("admin.panel.saveLicense")}
          pending={saveLicenseAction.isPending}
          onSubmit={() => saveLicenseAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="license-valid"
              value={licenseValid}
              onChange={setLicenseValid}
            >
              <SelectOption value="true">{t("admin.panel.valid")}</SelectOption>
              <SelectOption value="false">
                {t("admin.panel.invalid")}
              </SelectOption>
            </SelectInput>
          </div>
          <Field
            id="license-expiry"
            label={t("admin.panel.expiry")}
            value={licenseExpiry}
            onChange={setLicenseExpiry}
          />
        </FormRow>
      </Section>

      <Section
        title={t("admin.panel.cloudSetup")}
        error={cloud.error ?? saveCloud.error}
      >
        {cloudRecord ? (
          <p className="text-sm text-muted-foreground">
            {t("admin.panel.cloudRecord", {
              region: cloudRecord.region,
              group: cloudRecord.node_group,
            })}
          </p>
        ) : null}
        <FormRow
          submit={t("admin.panel.saveCloud")}
          pending={saveCloud.isPending}
          onSubmit={() => saveCloud.mutate(undefined)}
        >
          <Field
            id="cloud-region"
            label={t("admin.panel.region")}
            value={cloudRegion}
            onChange={setCloudRegion}
            required
          />
          <Field
            id="cloud-node-group"
            label={t("admin.panel.nodeGroup")}
            value={cloudGroup}
            onChange={setCloudGroup}
            required
          />
        </FormRow>
      </Section>
    </div>
  )
}
