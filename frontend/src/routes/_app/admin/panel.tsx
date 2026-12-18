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
      data?.available ? (data.version ?? "available") : "up to date",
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

  const [backupContent, setBackupContent] = useState("")
  const backupDb = useAction(async () => {
    const { data } = await backupPanelDatabase({ throwOnError: true })
    setBackupContent(data?.content_base64 ?? "")
  }, invalidate)
  const [restoreContent, setRestoreContent] = useText()
  const restoreDb = useAction(async () => {
    await restorePanelDatabase({
      body: { content_base64: restoreContent },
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
    setHits(data ?? [])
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
        title="Panel"
        description="Installation health, operations, certificates, database tools, and licensing."
      />

      <Section title="Hostname" error={hostname.error ?? saveHostname.error}>
        <p className="text-sm text-muted-foreground">
          Current: {hostname.data?.[0]?.hostname ?? "unknown"}
        </p>
        <FormRow
          submit="Save hostname"
          pending={saveHostname.isPending}
          onSubmit={() => saveHostname.mutate(undefined)}
        >
          <Field
            id="panel-hostname"
            label="Hostname"
            value={hostnameValue}
            onChange={setHostnameValue}
            required
          />
        </FormRow>
      </Section>

      <Section title="Panel information" error={info.error}>
        {host ? (
          <div className="grid grid-cols-2 gap-2 text-sm sm:grid-cols-4">
            <p>OS: {host.os}</p>
            <p>CPU: {host.cpu_model}</p>
            <p>Cores: {host.cpu_count}</p>
            <p>Memory: {host.memory_total_mb} MB</p>
            <p>Disk: {host.disk_total_gb} GB</p>
            <p>Panel: {host.panel_version}</p>
            <p>Agent: {host.agent_version}</p>
            <p>Node: {host.node_version}</p>
          </div>
        ) : null}
        <Button
          variant="outline"
          size="sm"
          disabled={restartServices.isPending}
          onClick={() => restartServices.mutate(undefined)}
        >
          Restart services
        </Button>
      </Section>

      <Section
        title="Operations"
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
            Maintenance:{" "}
            <Badge variant={current.maintenance ? "secondary" : "outline"}>
              {current.maintenance ? "on" : "off"}
            </Badge>
            {updateEntryEnabled ? (
              <>
                {" "}
                Update running:{" "}
                <Badge
                  variant={current.update_running ? "secondary" : "outline"}
                >
                  {current.update_running ? "yes" : "no"}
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
              ? "Disable maintenance"
              : "Enable maintenance"}
          </Button>
          {updateEntryEnabled ? (
            <>
              <Button
                variant="outline"
                size="sm"
                disabled={toggleUpdate.isPending}
                onClick={() => toggleUpdate.mutate(undefined)}
              >
                {current?.update_running ? "Finish update" : "Start update"}
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={checkUpdate.isPending}
                onClick={() => checkUpdate.mutate(undefined)}
              >
                Check update
              </Button>
              <Button
                variant="outline"
                size="sm"
                disabled={applyUpdate.isPending}
                onClick={() => applyUpdate.mutate(undefined)}
              >
                Apply update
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
              Update {updateStatusRecord.state ?? "idle"}:{" "}
              {updateStatusRecord.current_version}
              {updateStatusRecord.target_version
                ? ` -> ${updateStatusRecord.target_version}`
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
                Failed at {updateStatusRecord.failed_step}
                {updateStatusRecord.reason
                  ? `: ${updateStatusRecord.reason}`
                  : ""}
              </p>
            ) : null}
          </div>
        ) : null}
      </Section>

      <Section
        title="TLS certificate"
        error={certificate.error ?? issueCert.error}
      >
        {cert ? (
          <p className="text-sm text-muted-foreground">
            {cert.domain} · {cert.issuer} · expires {cert.expires_at}
            {cert.self_signed ? " · self-signed" : ""}
          </p>
        ) : (
          <p className="text-sm text-muted-foreground">No certificate.</p>
        )}
        <FormRow
          submit="Issue certificate"
          pending={issueCert.isPending}
          onSubmit={() => issueCert.mutate(undefined)}
        >
          <Field
            id="cert-domain"
            label="Domain"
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
              <SelectOption value="false">Self-signed</SelectOption>
              <SelectOption value="true">Let's Encrypt</SelectOption>
            </SelectInput>
          </div>
        </FormRow>
      </Section>

      <Section
        title="Database tools"
        error={backupDb.error ?? restoreDb.error ?? repairDb.error}
      >
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={backupDb.isPending}
            onClick={() => backupDb.mutate(undefined)}
          >
            Backup database
          </Button>
          <Button
            variant="outline"
            size="sm"
            disabled={repairDb.isPending}
            onClick={() => repairDb.mutate(undefined)}
          >
            Repair database
          </Button>
        </div>
        {backupContent !== "" ? (
          <p className="text-xs break-all text-muted-foreground">
            {backupContent}
          </p>
        ) : null}
        <FormRow
          submit="Restore database"
          pending={restoreDb.isPending}
          onSubmit={() => restoreDb.mutate(undefined)}
        >
          <Field
            id="restore-content"
            label="Backup content"
            value={restoreContent}
            onChange={setRestoreContent}
            required
          />
        </FormRow>
      </Section>

      <Section title="Search" error={runSearch.error}>
        <FormRow
          submit="Search"
          pending={runSearch.isPending}
          onSubmit={() => runSearch.mutate(undefined)}
        >
          <Field
            id="panel-search"
            label="Query"
            value={searchQuery}
            onChange={setSearchQuery}
          />
        </FormRow>
        <DataTable
          rows={hits}
          rowKey={(row) => `${row.kind}-${row.id}`}
          columns={[
            { header: "Kind", render: (row) => row.kind },
            { header: "Label", render: (row) => row.label },
          ]}
        />
      </Section>

      <Section title="License" error={license.error ?? saveLicenseAction.error}>
        {licenseRecord ? (
          <p className="text-sm text-muted-foreground">
            {licenseRecord.valid ? "Valid" : "Invalid"}
            {licenseRecord.expires_at
              ? ` · expires ${licenseRecord.expires_at}`
              : ""}
            {licenseRecord.warning ? ` · ${licenseRecord.warning}` : ""}
          </p>
        ) : null}
        <FormRow
          submit="Save license"
          pending={saveLicenseAction.isPending}
          onSubmit={() => saveLicenseAction.mutate(undefined)}
        >
          <div className="flex flex-col gap-1.5">
            <SelectInput
              id="license-valid"
              value={licenseValid}
              onChange={setLicenseValid}
            >
              <SelectOption value="true">Valid</SelectOption>
              <SelectOption value="false">Invalid</SelectOption>
            </SelectInput>
          </div>
          <Field
            id="license-expiry"
            label="Expiry (RFC 3339)"
            value={licenseExpiry}
            onChange={setLicenseExpiry}
          />
        </FormRow>
      </Section>

      <Section title="Cloud setup" error={cloud.error ?? saveCloud.error}>
        {cloudRecord ? (
          <p className="text-sm text-muted-foreground">
            Region {cloudRecord.region} · node group {cloudRecord.node_group}
          </p>
        ) : null}
        <FormRow
          submit="Save cloud setup"
          pending={saveCloud.isPending}
          onSubmit={() => saveCloud.mutate(undefined)}
        >
          <Field
            id="cloud-region"
            label="Region"
            value={cloudRegion}
            onChange={setCloudRegion}
            required
          />
          <Field
            id="cloud-node-group"
            label="Node group"
            value={cloudGroup}
            onChange={setCloudGroup}
            required
          />
        </FormRow>
      </Section>
    </div>
  )
}
