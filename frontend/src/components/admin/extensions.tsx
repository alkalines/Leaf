import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { getPanelSettings, updatePanelSettings } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { errorMessage, useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { AdminPageHeader } from "./common"
import { hasPermission } from "./permissions"
import { ExtensionHub } from "./platform/extension-hub"
import { ExtensionManagement } from "./platform/extension-management"

/// Extension host, safe and development mode, import limit, and hub settings.
export function ExtensionsScreen() {
  const queryClient = useQueryClient()
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const [safeMode, setSafeMode] = useState(false)
  const [developmentMode, setDevelopmentMode] = useState(false)
  const [importSizeLimit, setImportSizeLimit] = useState("0")
  const [hubUrl, setHubUrl] = useState("")
  const [hubUsername, setHubUsername] = useState("")
  const [hubToken, setHubToken] = useState("")

  const settings = useQuery({
    queryKey: ["admin", "settings"],
    queryFn: async () => {
      try {
        const { data } = await getPanelSettings({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    const extensions = settings.data?.extensions
    if (!extensions) {
      return
    }
    setSafeMode(extensions.safe_mode)
    setDevelopmentMode(extensions.development_mode)
    setImportSizeLimit(String(extensions.import_size_limit_bytes))
    setHubUrl(extensions.hub_url)
    setHubUsername(extensions.hub_username)
    setHubToken("")
  }, [settings.data])

  const save = useMutation({
    mutationFn: async () => {
      const { data } = await updatePanelSettings({
        body: {
          extension_safe_mode: safeMode,
          extension_development_mode: developmentMode,
          extension_import_size_limit_bytes: Number(importSizeLimit),
          extension_hub_url: hubUrl,
          extension_hub_username: hubUsername,
          extension_hub_token: hubToken.trim() === "" ? undefined : hubToken,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      queryClient.setQueryData(["admin", "settings"], data)
      toast.success("Extension settings saved.")
    },
  })

  const locks = settings.data?.locks
  const locked =
    !canUpdate || Boolean(locks?.read_only) || Boolean(locks?.demo_mode)
  const failure = settings.error ?? save.error

  return (
    <div className="flex flex-col gap-6">
      <AdminPageHeader
        title="Extensions"
        description="Installed extensions, host settings, and the extension hub."
      />

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      {locks?.read_only || locks?.demo_mode ? (
        <p className="text-sm text-muted-foreground">
          Settings are read-only in this environment.
        </p>
      ) : null}

      <ExtensionManagement canUpdate={canUpdate} />
      <SettingsGroup
        title="Extension host"
        description="Controls how installed extensions load and how large an import may be."
      >
        <SettingsRow
          title="Safe mode"
          description="Load no extensions and start the panel normally."
          htmlFor="extension-safe-mode"
        >
          <Switch
            id="extension-safe-mode"
            checked={safeMode}
            disabled={locked}
            onCheckedChange={setSafeMode}
          />
        </SettingsRow>
        <SettingsRow
          title="Development mode"
          description="Surface extension errors while developing."
          htmlFor="extension-development-mode"
        >
          <Switch
            id="extension-development-mode"
            checked={developmentMode}
            disabled={locked}
            onCheckedChange={setDevelopmentMode}
          />
        </SettingsRow>
        <SettingsRow
          title="Import size limit"
          description="Largest extension package accepted, in bytes."
          htmlFor="extension-import-limit"
        >
          <Input
            id="extension-import-limit"
            type="number"
            className="w-full sm:w-48"
            value={importSizeLimit}
            disabled={locked}
            onChange={(event) => setImportSizeLimit(event.target.value)}
          />
        </SettingsRow>
      </SettingsGroup>

      <SettingsGroup
        title="Extension hub"
        description="Where the panel browses and installs extensions."
      >
        <SettingsRow
          title="Hub URL"
          description="Base URL of the extension hub."
          htmlFor="extension-hub-url"
        >
          <Input
            id="extension-hub-url"
            className="w-full sm:w-80"
            value={hubUrl}
            disabled={locked}
            onChange={(event) => setHubUrl(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Hub username"
          description="Username used to authenticate with the hub."
          htmlFor="extension-hub-username"
        >
          <Input
            id="extension-hub-username"
            className="w-full sm:w-64"
            value={hubUsername}
            disabled={locked}
            onChange={(event) => setHubUsername(event.target.value)}
          />
        </SettingsRow>
        <SettingsRow
          title="Hub token"
          description={
            settings.data?.extensions.hub_token_set
              ? "A token is stored. Leave blank to keep it."
              : "No token is stored."
          }
          htmlFor="extension-hub-token"
        >
          <div className="flex items-center gap-2">
            {settings.data?.extensions.hub_token_set ? (
              <Badge variant="secondary">stored</Badge>
            ) : null}
            <Input
              id="extension-hub-token"
              type="password"
              className="w-full sm:w-64"
              value={hubToken}
              disabled={locked}
              onChange={(event) => setHubToken(event.target.value)}
            />
          </div>
        </SettingsRow>
      </SettingsGroup>

      <div className="flex justify-end">
        <Button
          type="button"
          disabled={locked || save.isPending}
          onClick={() => save.mutate(undefined)}
        >
          {save.isPending ? "Saving..." : "Save extension settings"}
        </Button>
      </div>

      <ExtensionHub
        canUpdate={canUpdate}
        hubUrl={settings.data?.extensions.hub_url ?? ""}
      />
    </div>
  )
}
