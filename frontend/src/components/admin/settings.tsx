import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { CircleCheck, CircleX, Pencil, Plus, Trash2 } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import { toast } from "sonner"
import {
  type BrandingView,
  createSsoProvider,
  deleteSsoProvider,
  getBranding,
  type ProviderView,
  setSsoProviderEnabled,
  updateBranding,
  updateSsoProvider,
} from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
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
  ColorPicker,
  ColorPickerArea,
  ColorPickerAreaThumb,
  ColorPickerContent,
  ColorPickerControl,
  ColorPickerInput,
  ColorPickerSlider,
  ColorPickerSwatchPreview,
  ColorPickerTrigger,
  ColorPickerView,
} from "@/components/ui/color-picker"
import { Input } from "@/components/ui/input"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/components/ui/input-group"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { FormSheet } from "@/features/admin/form-sheet"
import { fetchPage } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
import { PanelRuntimeSettings } from "./runtime-settings"
import {
  LdapSettingsTab,
  LoginThrottleSettingsTab,
  SupportAccessSettingsTab,
} from "./settings-security"

type BrandingDraft = {
  siteName: string
  logo: string
  favicon: string
  primaryColor: string
  accentColor: string
  defaultTheme: string
  lightEnabled: boolean
  darkEnabled: boolean
  forcedTheme: string
  attributionVisible: boolean
  avatarProvider: string
}

type ProviderDraft = {
  kind: string
  providerId: string
  issuer: string
  clientId: string
  clientSecret: string
  scopes: string
  callbackUrl: string
  enabled: boolean
  organizationId: string
}

const THEMES = ["system", "light", "dark"] as const
const AVATAR_PROVIDERS = ["initials", "gravatar", "uploads"] as const
const PROVIDER_KINDS = ["oidc", "social", "organization"] as const

function draftFromBranding(branding: BrandingView): BrandingDraft {
  return {
    siteName: branding.site_name,
    logo: branding.logo ?? "",
    favicon: branding.favicon ?? "",
    primaryColor: branding.primary_color,
    accentColor: branding.accent_color,
    defaultTheme: branding.default_theme,
    lightEnabled: branding.light_enabled,
    darkEnabled: branding.dark_enabled,
    forcedTheme: branding.forced_theme ?? "none",
    attributionVisible: branding.attribution_visible,
    avatarProvider: branding.avatar_provider,
  }
}

function providerDraft(provider: ProviderView | null): ProviderDraft {
  return {
    kind: provider?.kind ?? "oidc",
    providerId: provider?.provider_id ?? "",
    issuer: provider?.issuer ?? "",
    clientId: provider?.client_id ?? "",
    clientSecret: "",
    scopes: (provider?.scopes ?? []).join(", "),
    callbackUrl: provider?.callback_url ?? "",
    enabled: provider?.enabled ?? false,
    organizationId: provider?.organization_id ?? "",
  }
}

function BrandingColorField({
  id,
  label,
  value,
  disabled,
  onChange,
}: {
  id: string
  label: string
  value: string
  disabled: boolean
  onChange: (value: string) => void
}) {
  return (
    <ColorPicker
      className="w-full sm:w-64"
      value={value}
      format="hsla"
      positioning={{ placement: "bottom-start", gutter: 6 }}
      disabled={disabled}
      onValueChange={(details) =>
        onChange(details.value.toString("hex").toLowerCase())
      }
    >
      <ColorPickerControl>
        <InputGroup>
          <InputGroupAddon>
            <ColorPickerTrigger
              aria-label={`Choose ${label.toLowerCase()}`}
              className="rounded-full outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <ColorPickerSwatchPreview />
            </ColorPickerTrigger>
          </InputGroupAddon>
          <ColorPickerInput asChild id={id}>
            <InputGroupInput aria-label={label} disabled={disabled} />
          </ColorPickerInput>
        </InputGroup>
      </ColorPickerControl>
      <ColorPickerContent>
        <ColorPickerArea>
          <ColorPickerAreaThumb />
        </ColorPickerArea>
        <ColorPickerView format="hsla">
          <ColorPickerSlider channel="hue" />
        </ColorPickerView>
      </ColorPickerContent>
    </ColorPicker>
  )
}

export function AdminGeneralSettingsSections() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const canSsoList = account ? hasPermission(account, "sso list") : false
  const canSsoCreate = account ? hasPermission(account, "sso create") : false
  const canSsoUpdate = account ? hasPermission(account, "sso update") : false
  const canSsoDelete = account ? hasPermission(account, "sso delete") : false
  const [draft, setDraft] = useState<BrandingDraft | null>(null)
  const [providerEditor, setProviderEditor] = useState<{
    provider: ProviderView | null
  } | null>(null)
  const [providerForm, setProviderForm] = useState<ProviderDraft>(
    providerDraft(null),
  )
  const [deletingProvider, setDeletingProvider] = useState<ProviderView | null>(
    null,
  )

  const branding = useQuery({
    queryKey: adminKeys.branding,
    queryFn: async () => {
      try {
        const { data } = await getBranding({ throwOnError: true })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    if (branding.data && draft === null) {
      setDraft(draftFromBranding(branding.data))
    }
  }, [branding.data, draft])

  const saveBranding = useMutation({
    mutationFn: async (input: BrandingDraft) => {
      const { data } = await updateBranding({
        body: {
          site_name: input.siteName,
          logo: input.logo.trim() === "" ? null : input.logo,
          favicon: input.favicon.trim() === "" ? null : input.favicon,
          primary_color: input.primaryColor,
          accent_color: input.accentColor,
          default_theme: input.defaultTheme,
          light_enabled: input.lightEnabled,
          dark_enabled: input.darkEnabled,
          forced_theme: input.forcedTheme === "none" ? null : input.forcedTheme,
          attribution_visible: input.attributionVisible,
          avatar_provider: input.avatarProvider,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      setDraft(draftFromBranding(data))
      toast.success("General settings saved.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.branding })
    },
  })

  const saveProvider = useMutation({
    mutationFn: async (input: { id: string | null; draft: ProviderDraft }) => {
      const body = {
        kind: input.draft.kind,
        provider_id: input.draft.providerId,
        issuer: input.draft.issuer.trim() === "" ? null : input.draft.issuer,
        client_id: input.draft.clientId,
        client_secret: input.draft.clientSecret,
        scopes: input.draft.scopes
          .split(",")
          .map((scope) => scope.trim())
          .filter((scope) => scope !== ""),
        callback_url: input.draft.callbackUrl,
        enabled: input.draft.enabled,
        organization_id:
          input.draft.organizationId.trim() === ""
            ? null
            : input.draft.organizationId,
      }

      if (input.id === null) {
        const { data } = await createSsoProvider({
          body,
          throwOnError: true,
        })

        return data
      }

      const { data } = await updateSsoProvider({
        path: { id: input.id },
        body,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setProviderEditor(null)
      toast.success("Authentication provider saved.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const toggleProvider = useMutation({
    mutationFn: async (input: { id: string; enabled: boolean }) => {
      await setSsoProviderEnabled({
        path: { id: input.id },
        body: { enabled: input.enabled },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      toast.success("Authentication provider updated.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const removeProvider = useMutation({
    mutationFn: async (id: string) => {
      await deleteSsoProvider({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeletingProvider(null)
      toast.success("Authentication provider removed.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const failure =
    saveBranding.error ??
    saveProvider.error ??
    toggleProvider.error ??
    removeProvider.error

  const providerColumns = useMemo<ColumnDef<DataGridFeatures, ProviderView>[]>(
    () => [
      {
        accessorKey: "provider_id",
        id: "provider",
        header: ({ column }) => (
          <DataGridColumnHeader title="Provider" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.provider_id}</span>
        ),
        enableSorting: true,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={row.original.enabled ? "default" : "outline"}>
            {row.original.enabled ? "enabled" : "disabled"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-8">
      <ErrorAlert error={failure} />

      {draft ? (
        <form
          className="flex flex-col gap-8"
          onSubmit={(event) => {
            event.preventDefault()
            saveBranding.mutate(draft)
          }}
        >
          <SettingsGroup
            title="Branding"
            description="Name, identity, colors, and appearance defaults shown across the panel."
          >
            <SettingsRow
              title="Site name"
              description="Shown in the browser title and wordmark."
              htmlFor="branding-site-name"
            >
              <Input
                id="branding-site-name"
                className="w-full sm:w-64"
                value={draft.siteName}
                disabled={!canUpdate}
                onChange={(event) =>
                  setDraft({ ...draft, siteName: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Avatar provider"
              description="Choose where user avatars come from."
              htmlFor="branding-avatar-provider"
            >
              <Select
                value={draft.avatarProvider}
                disabled={!canUpdate}
                onValueChange={(value) =>
                  setDraft({ ...draft, avatarProvider: value })
                }
              >
                <SelectTrigger
                  id="branding-avatar-provider"
                  className="w-full sm:w-44"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {AVATAR_PROVIDERS.map((provider) => (
                    <SelectItem key={provider} value={provider}>
                      {provider}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title="Primary color"
              description="Used for primary actions and brand surfaces."
            >
              <BrandingColorField
                id="branding-primary"
                label="Primary color"
                value={draft.primaryColor}
                disabled={!canUpdate}
                onChange={(value) =>
                  setDraft({ ...draft, primaryColor: value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Accent color"
              description="Used for highlights and interactive details."
            >
              <BrandingColorField
                id="branding-accent"
                label="Accent color"
                value={draft.accentColor}
                disabled={!canUpdate}
                onChange={(value) => setDraft({ ...draft, accentColor: value })}
              />
            </SettingsRow>
            <SettingsRow
              title="Logo"
              description="Data URI for the wordmark logo. Leave empty to show the site name."
              htmlFor="branding-logo"
            >
              <Input
                id="branding-logo"
                className="w-full sm:w-64"
                value={draft.logo}
                disabled={!canUpdate}
                onChange={(event) =>
                  setDraft({ ...draft, logo: event.target.value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Favicon"
              description="Data URI for the browser tab icon."
              htmlFor="branding-favicon"
            >
              <Input
                id="branding-favicon"
                className="w-full sm:w-64"
                value={draft.favicon}
                disabled={!canUpdate}
                onChange={(event) =>
                  setDraft({ ...draft, favicon: event.target.value })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup
            title="Appearance"
            description="Control which modes are offered and which one loads first."
          >
            <SettingsRow
              title="Default theme"
              description="Applied when a user has no saved preference."
              htmlFor="branding-default-theme"
            >
              <Select
                value={draft.defaultTheme}
                disabled={!canUpdate}
                onValueChange={(value) =>
                  setDraft({ ...draft, defaultTheme: value })
                }
              >
                <SelectTrigger
                  id="branding-default-theme"
                  className="w-full sm:w-40"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {THEMES.map((theme) => (
                    <SelectItem key={theme} value={theme}>
                      {theme}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title="Forced theme"
              description="Overrides every user choice while set."
              htmlFor="branding-forced-theme"
            >
              <Select
                value={draft.forcedTheme}
                disabled={!canUpdate}
                onValueChange={(value) =>
                  setDraft({ ...draft, forcedTheme: value })
                }
              >
                <SelectTrigger
                  id="branding-forced-theme"
                  className="w-full sm:w-40"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">Not forced</SelectItem>
                  {THEMES.map((theme) => (
                    <SelectItem key={theme} value={theme}>
                      {theme}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title="Light mode"
              description="Offer the light palette to users."
            >
              <Switch
                id="branding-light-enabled"
                aria-label="Light mode enabled"
                checked={draft.lightEnabled}
                disabled={!canUpdate}
                onCheckedChange={(checked) =>
                  setDraft({ ...draft, lightEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Dark mode"
              description="Offer the dark palette to users."
            >
              <Switch
                id="branding-dark-enabled"
                aria-label="Dark mode enabled"
                checked={draft.darkEnabled}
                disabled={!canUpdate}
                onCheckedChange={(checked) =>
                  setDraft({ ...draft, darkEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Attribution footer"
              description="Show “Powered by Alkalines Leaf” at the bottom of the panel."
            >
              <Switch
                id="branding-attribution-visible"
                aria-label="Show attribution footer"
                checked={draft.attributionVisible}
                disabled={!canUpdate}
                onCheckedChange={(checked) =>
                  setDraft({ ...draft, attributionVisible: checked })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          {canUpdate ? (
            <div>
              <Button type="submit" disabled={saveBranding.isPending}>
                {saveBranding.isPending ? "Saving" : "Save general settings"}
              </Button>
            </div>
          ) : null}
        </form>
      ) : null}

      {canSsoList ? (
        <ResourceTable
          title="Authentication providers"
          description="Configure OIDC, social, and organization-scoped sign-in providers."
          columns={providerColumns}
          getRowId={(provider) => provider.id}
          getRowLabel={(provider) => provider.provider_id}
          queryKey={adminKeys.ssoProviders}
          query={(request) =>
            fetchPage<ProviderView>("/api/v1/sso/providers", request)
          }
          searchPlaceholder="Search providers…"
          filters={[
            { key: "provider_id", label: "Provider", type: "text" },
            { key: "kind", label: "Kind", type: "text" },
            { key: "enabled", label: "Status", type: "text" },
          ]}
          rowActions={(provider) => {
            const actions: RowAction[] = []
            if (canSsoUpdate) {
              actions.push({
                label: provider.enabled ? "Disable" : "Enable",
                icon: provider.enabled ? CircleX : CircleCheck,
                disabled: toggleProvider.isPending,
                onSelect: () => {
                  toggleProvider.mutate({
                    id: provider.id,
                    enabled: !provider.enabled,
                  })
                },
              })
              actions.push({
                label: "Edit",
                icon: Pencil,
                onSelect: () => {
                  setProviderEditor({ provider })
                  setProviderForm(providerDraft(provider))
                },
              })
            }
            if (canSsoDelete) {
              actions.push({
                label: "Remove",
                icon: Trash2,
                destructive: true,
                onSelect: () => setDeletingProvider(provider),
              })
            }
            return actions
          }}
          actions={
            canSsoCreate
              ? [
                  {
                    label: "Add provider",
                    icon: Plus,
                    variant: "outline",
                    onClick: () => {
                      setProviderEditor({ provider: null })
                      setProviderForm(providerDraft(null))
                    },
                  },
                ]
              : undefined
          }
        />
      ) : null}

      <FormSheet
        open={providerEditor !== null}
        onOpenChange={(open) => {
          if (!open) setProviderEditor(null)
        }}
        title={
          providerEditor?.provider
            ? "Edit authentication provider"
            : "Add authentication provider"
        }
        description="Configure an OIDC, social, or organization-scoped provider."
        submitLabel="Save provider"
        pending={saveProvider.isPending}
        error={saveProvider.error}
        onSubmit={() => {
          if (providerEditor) {
            saveProvider.mutate({
              id: providerEditor.provider?.id ?? null,
              draft: providerForm,
            })
          }
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-kind">Kind</Label>
          <Select
            value={providerForm.kind}
            onValueChange={(value) =>
              setProviderForm({ ...providerForm, kind: value })
            }
          >
            <SelectTrigger id="provider-kind" className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PROVIDER_KINDS.map((kind) => (
                <SelectItem key={kind} value={kind}>
                  {kind}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-id">Provider id</Label>
          <Input
            id="provider-id"
            required
            value={providerForm.providerId}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                providerId: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-issuer">Issuer URL</Label>
          <Input
            id="provider-issuer"
            value={providerForm.issuer}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                issuer: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-client-id">Client id</Label>
          <Input
            id="provider-client-id"
            required
            value={providerForm.clientId}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                clientId: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-client-secret">Client secret</Label>
          <Input
            id="provider-client-secret"
            type="password"
            required
            value={providerForm.clientSecret}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                clientSecret: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-callback-url">Callback URL</Label>
          <Input
            id="provider-callback-url"
            required
            value={providerForm.callbackUrl}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                callbackUrl: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-scopes">Scopes (comma-separated)</Label>
          <Input
            id="provider-scopes"
            value={providerForm.scopes}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                scopes: event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="provider-organization">
            Organization id (for organization-scoped providers)
          </Label>
          <Input
            id="provider-organization"
            value={providerForm.organizationId}
            onChange={(event) =>
              setProviderForm({
                ...providerForm,
                organizationId: event.target.value,
              })
            }
          />
        </div>
        <label
          htmlFor="provider-enabled"
          className="flex items-center gap-2 text-sm"
        >
          <Switch
            id="provider-enabled"
            checked={providerForm.enabled}
            onCheckedChange={(checked) =>
              setProviderForm({ ...providerForm, enabled: checked })
            }
          />
          Enable provider
        </label>
      </FormSheet>

      <AlertDialog
        open={deletingProvider !== null}
        onOpenChange={(open) => !open && setDeletingProvider(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove provider</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {deletingProvider?.provider_id}? Accounts that sign in
              through it lose that method.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeProvider.isPending}
              onClick={() => {
                if (deletingProvider) {
                  removeProvider.mutate(deletingProvider.id)
                }
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <PanelRuntimeSettings />
      <LdapSettingsTab />
      <LoginThrottleSettingsTab />
      <SupportAccessSettingsTab />
    </div>
  )
}
