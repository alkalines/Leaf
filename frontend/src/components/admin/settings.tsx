import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import {
  type BrandingView,
  createSsoProvider,
  deleteSsoProvider,
  getBranding,
  listSsoProviders,
  type ProviderView,
  setSsoProviderEnabled,
  updateBranding,
  updateSsoProvider,
} from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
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
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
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
import { DataTable } from "@/features/admin/kit"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { AdminPageHeader, ErrorAlert } from "./common"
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
  const { t } = useTranslation()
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
              aria-label={t("admin.settings.choose", {
                label: label.toLowerCase(),
              })}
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

export function AdminSettingsScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const { t } = useTranslation()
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

  const providers = useQuery({
    queryKey: adminKeys.ssoProviders,
    enabled: canSsoList,
    queryFn: async () => {
      try {
        const { data } = await listSsoProviders({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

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
      toast.success(t("admin.settings.saved"))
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
      toast.success(t("admin.settings.providerSaved"))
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
      toast.success(t("admin.settings.providerUpdated"))
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const removeProvider = useMutation({
    mutationFn: async (id: string) => {
      await deleteSsoProvider({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      toast.success(t("admin.settings.providerRemoved"))
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const failure =
    saveBranding.error ??
    saveProvider.error ??
    toggleProvider.error ??
    removeProvider.error

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title={t("admin.settings.title")}
        description={t("admin.settings.description")}
      />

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
            title={t("admin.settings.branding")}
            description={t("admin.settings.brandingDesc")}
          >
            <SettingsRow
              title={t("admin.settings.siteName")}
              description={t("admin.settings.siteNameDesc")}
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
              title={t("admin.settings.avatarProvider")}
              description={t("admin.settings.avatarProviderDesc")}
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
                      {provider === "initials"
                        ? t("admin.settings.avatar.initials")
                        : provider === "gravatar"
                          ? t("admin.settings.avatar.gravatar")
                          : t("admin.settings.avatar.uploads")}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.primaryColor")}
              description={t("admin.settings.primaryColorDesc")}
            >
              <BrandingColorField
                id="branding-primary"
                label={t("admin.settings.primaryColor")}
                value={draft.primaryColor}
                disabled={!canUpdate}
                onChange={(value) =>
                  setDraft({ ...draft, primaryColor: value })
                }
              />
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.accentColor")}
              description={t("admin.settings.accentColorDesc")}
            >
              <BrandingColorField
                id="branding-accent"
                label={t("admin.settings.accentColor")}
                value={draft.accentColor}
                disabled={!canUpdate}
                onChange={(value) => setDraft({ ...draft, accentColor: value })}
              />
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.logo")}
              description={t("admin.settings.logoDesc")}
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
              title={t("admin.settings.favicon")}
              description={t("admin.settings.faviconDesc")}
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
            title={t("admin.settings.appearance")}
            description={t("admin.settings.appearanceDesc")}
          >
            <SettingsRow
              title={t("admin.settings.defaultTheme")}
              description={t("admin.settings.defaultThemeDesc")}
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
                      {t(`account.menu.theme.${theme}`)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.forcedTheme")}
              description={t("admin.settings.forcedThemeDesc")}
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
                  <SelectItem value="none">
                    {t("admin.settings.notForced")}
                  </SelectItem>
                  {THEMES.map((theme) => (
                    <SelectItem key={theme} value={theme}>
                      {t(`account.menu.theme.${theme}`)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.lightMode")}
              description={t("admin.settings.lightModeDesc")}
            >
              <Switch
                id="branding-light-enabled"
                aria-label={t("admin.settings.lightModeEnabled")}
                checked={draft.lightEnabled}
                disabled={!canUpdate}
                onCheckedChange={(checked) =>
                  setDraft({ ...draft, lightEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.darkMode")}
              description={t("admin.settings.darkModeDesc")}
            >
              <Switch
                id="branding-dark-enabled"
                aria-label={t("admin.settings.darkModeEnabled")}
                checked={draft.darkEnabled}
                disabled={!canUpdate}
                onCheckedChange={(checked) =>
                  setDraft({ ...draft, darkEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title={t("admin.settings.attribution")}
              description={t("admin.settings.attributionDesc")}
            >
              <Switch
                id="branding-attribution-visible"
                aria-label={t("admin.settings.attributionEnabled")}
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
                {saveBranding.isPending
                  ? t("common.saving")
                  : t("admin.settings.saveGeneral")}
              </Button>
            </div>
          ) : null}
        </form>
      ) : null}

      {canSsoList ? (
        <SettingsGroup
          title={t("admin.settings.authProviders")}
          description={t("admin.settings.authProvidersDesc")}
          actions={
            canSsoCreate ? (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setProviderEditor({ provider: null })
                  setProviderForm(providerDraft(null))
                }}
              >
                {t("admin.settings.addProvider")}
              </Button>
            ) : null
          }
        >
          <div className="p-4">
            <DataTable
              rows={providers.data ?? []}
              rowKey={(provider) => provider.id}
              empty={t("admin.settings.noProviders")}
              columns={[
                {
                  header: t("admin.settings.provider"),
                  render: (provider) => (
                    <span className="font-medium">{provider.provider_id}</span>
                  ),
                },
                {
                  header: t("common.kind"),
                  render: (provider) => provider.kind,
                },
                {
                  header: t("common.status"),
                  render: (provider) => (
                    <Badge variant={provider.enabled ? "default" : "outline"}>
                      {provider.enabled
                        ? t("common.enabled")
                        : t("common.disabled")}
                    </Badge>
                  ),
                },
                {
                  header: "",
                  render: (provider: ProviderView) => (
                    <div className="flex flex-nowrap gap-2">
                      {canSsoUpdate ? (
                        <>
                          <Button
                            variant="outline"
                            size="sm"
                            disabled={toggleProvider.isPending}
                            onClick={() => {
                              toggleProvider.mutate({
                                id: provider.id,
                                enabled: !provider.enabled,
                              })
                            }}
                          >
                            {provider.enabled
                              ? t("common.disable")
                              : t("common.enable")}
                          </Button>
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => {
                              setProviderEditor({ provider })
                              setProviderForm(providerDraft(provider))
                            }}
                          >
                            {t("common.edit")}
                          </Button>
                        </>
                      ) : null}
                      {canSsoDelete ? (
                        <Button
                          variant="destructive"
                          size="sm"
                          disabled={removeProvider.isPending}
                          onClick={() => {
                            removeProvider.mutate(provider.id)
                          }}
                        >
                          {t("common.remove")}
                        </Button>
                      ) : null}
                    </div>
                  ),
                },
              ]}
            />
          </div>
        </SettingsGroup>
      ) : null}

      {providerEditor ? (
        <Dialog open onOpenChange={(open) => !open && setProviderEditor(null)}>
          <DialogContent className="max-w-lg">
            <DialogHeader>
              <DialogTitle>
                {providerEditor.provider
                  ? t("admin.settings.editProvider")
                  : t("admin.settings.addProviderTitle")}
              </DialogTitle>
              <DialogDescription>
                {t("admin.settings.providerDesc")}
              </DialogDescription>
            </DialogHeader>
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault()
                saveProvider.mutate({
                  id: providerEditor.provider?.id ?? null,
                  draft: providerForm,
                })
              }}
            >
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="provider-kind">{t("common.kind")}</Label>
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
                        {kind === "oidc"
                          ? t("admin.settings.kind.oidc")
                          : kind === "social"
                            ? t("admin.settings.kind.social")
                            : t("admin.settings.kind.organization")}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="provider-id">
                  {t("admin.settings.providerId")}
                </Label>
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
                <Label htmlFor="provider-issuer">
                  {t("admin.settings.issuerUrl")}
                </Label>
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
                <Label htmlFor="provider-client-id">
                  {t("admin.settings.clientId")}
                </Label>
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
                <Label htmlFor="provider-client-secret">
                  {t("admin.settings.clientSecret")}
                </Label>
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
                <Label htmlFor="provider-callback-url">
                  {t("admin.settings.callbackUrl")}
                </Label>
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
                <Label htmlFor="provider-scopes">
                  {t("admin.settings.scopes")}
                </Label>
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
                  {t("admin.settings.organizationId")}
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
                {t("admin.settings.enableProvider")}
              </label>
              <DialogFooter>
                <Button type="submit" disabled={saveProvider.isPending}>
                  {saveProvider.isPending
                    ? t("common.saving")
                    : t("admin.settings.saveProvider")}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        </Dialog>
      ) : null}

      <PanelRuntimeSettings />
      <LdapSettingsTab />
      <LoginThrottleSettingsTab />
      <SupportAccessSettingsTab />
    </div>
  )
}
