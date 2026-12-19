import type { ColumnDef } from "@tanstack/react-table"
import { useMemo, useState } from "react"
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
  type SearchHitView,
  saveCloudSetup,
  saveLicense,
  searchPanel,
  setMaintenance,
  setPanelHostname,
  setUpdateRunning,
} from "@/client"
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
import { filterItems } from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { isRootAdmin } from "./permissions"
export function AdminPanelSections() {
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

  const searchColumns = useMemo<ColumnDef<DataGridFeatures, SearchHitView>[]>(
    () => [
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "label",
        id: "label",
        header: ({ column }) => (
          <DataGridColumnHeader title="Label" column={column} visibility />
        ),
        cell: ({ row }) => row.original.label,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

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
        {backupLocation !== "" ? (
          <p className="text-xs break-all text-muted-foreground">
            Archive location: {backupLocation}
          </p>
        ) : null}
        <FormRow
          submit="Restore database"
          pending={restoreDb.isPending}
          onSubmit={() => setRestoreConfirmOpen(true)}
        >
          <Field
            id="restore-content"
            label="Backup content"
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
              <AlertDialogTitle>Restore panel database</AlertDialogTitle>
              <AlertDialogDescription>
                This replaces the current panel database with the supplied
                backup. This action cannot be undone.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                disabled={restoreDb.isPending}
                onClick={() => {
                  setRestoreConfirmOpen(false)
                  restoreDb.mutate(undefined)
                }}
              >
                Restore database
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </Section>

      <ResourceTable
        title="Search"
        description="Find panel resources by name."
        columns={searchColumns}
        getRowId={(hit) => `${hit.kind}-${hit.id}`}
        queryKey={["panel", "search"]}
        query={async (request) => {
          const term = (request.search ?? "").trim()
          if (term === "") {
            return {
              data: [],
              meta: { page: 1, per_page: request.perPage, total: 0 },
            }
          }
          const { data } = await searchPanel({
            query: { q: term },
            throwOnError: true,
          })
          const hits = filterItems(data?.data ?? [], request.filter)
          const start = (request.page - 1) * request.perPage
          return {
            data: hits.slice(start, start + request.perPage),
            meta: {
              page: request.page,
              per_page: request.perPage,
              total: hits.length,
            },
          }
        }}
        searchPlaceholder="Search panel resources…"
        showRowActions={false}
      />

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
