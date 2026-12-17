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
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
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
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      <ColorPicker
        className="w-full"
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
    </div>
  )
}

export function AdminSettingsScreen() {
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
      toast.success("Authentication provider removed.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const failure =
    saveBranding.error ??
    saveProvider.error ??
    toggleProvider.error ??
    removeProvider.error

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="General Settings"
        description="Branding, themes, naming, attribution, and authentication providers."
      />

      <Tabs defaultValue="general" className="gap-4">
        <TabsList className="h-auto flex-wrap justify-start">
          <TabsTrigger value="general">General</TabsTrigger>
          <TabsTrigger value="ldap">LDAP</TabsTrigger>
          <TabsTrigger value="throttle">Login throttling</TabsTrigger>
          <TabsTrigger value="support">Support access</TabsTrigger>
        </TabsList>
        <TabsContent value="general" className="flex flex-col gap-4">
          <ErrorAlert error={failure} />

          {draft ? (
            <form
              className="flex flex-col gap-3 rounded-xl border p-3"
              onSubmit={(event) => {
                event.preventDefault()
                saveBranding.mutate(draft)
              }}
            >
              <h2 className="text-sm font-semibold">Branding</h2>

              <div className="grid gap-3 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-site-name">Site name</Label>
                  <Input
                    id="branding-site-name"
                    value={draft.siteName}
                    disabled={!canUpdate}
                    onChange={(event) =>
                      setDraft({ ...draft, siteName: event.target.value })
                    }
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-avatar-provider">
                    Avatar provider
                  </Label>
                  <Select
                    value={draft.avatarProvider}
                    disabled={!canUpdate}
                    onValueChange={(value) =>
                      setDraft({ ...draft, avatarProvider: value })
                    }
                  >
                    <SelectTrigger
                      id="branding-avatar-provider"
                      className="w-full"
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
                </div>
                <BrandingColorField
                  id="branding-primary"
                  label="Primary color"
                  value={draft.primaryColor}
                  disabled={!canUpdate}
                  onChange={(value) =>
                    setDraft({ ...draft, primaryColor: value })
                  }
                />
                <BrandingColorField
                  id="branding-accent"
                  label="Accent color"
                  value={draft.accentColor}
                  disabled={!canUpdate}
                  onChange={(value) =>
                    setDraft({ ...draft, accentColor: value })
                  }
                />
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-logo">Logo data URI</Label>
                  <Input
                    id="branding-logo"
                    value={draft.logo}
                    disabled={!canUpdate}
                    onChange={(event) =>
                      setDraft({ ...draft, logo: event.target.value })
                    }
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-favicon">Favicon data URI</Label>
                  <Input
                    id="branding-favicon"
                    value={draft.favicon}
                    disabled={!canUpdate}
                    onChange={(event) =>
                      setDraft({ ...draft, favicon: event.target.value })
                    }
                  />
                </div>
              </div>

              <div className="grid gap-3 sm:grid-cols-3">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-default-theme">Default theme</Label>
                  <Select
                    value={draft.defaultTheme}
                    disabled={!canUpdate}
                    onValueChange={(value) =>
                      setDraft({ ...draft, defaultTheme: value })
                    }
                  >
                    <SelectTrigger
                      id="branding-default-theme"
                      className="w-full"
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
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="branding-forced-theme">Forced theme</Label>
                  <Select
                    value={draft.forcedTheme}
                    disabled={!canUpdate}
                    onValueChange={(value) =>
                      setDraft({ ...draft, forcedTheme: value })
                    }
                  >
                    <SelectTrigger
                      id="branding-forced-theme"
                      className="w-full"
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
                </div>
                <div className="flex flex-col gap-2">
                  <label
                    htmlFor="branding-light-enabled"
                    className="flex items-center gap-2 text-sm"
                  >
                    <Checkbox
                      id="branding-light-enabled"
                      checked={draft.lightEnabled}
                      disabled={!canUpdate}
                      onCheckedChange={(checked) =>
                        setDraft({ ...draft, lightEnabled: checked === true })
                      }
                    />
                    Light mode enabled
                  </label>
                  <label
                    htmlFor="branding-dark-enabled"
                    className="flex items-center gap-2 text-sm"
                  >
                    <Checkbox
                      id="branding-dark-enabled"
                      checked={draft.darkEnabled}
                      disabled={!canUpdate}
                      onCheckedChange={(checked) =>
                        setDraft({ ...draft, darkEnabled: checked === true })
                      }
                    />
                    Dark mode enabled
                  </label>
                  <label
                    htmlFor="branding-attribution-visible"
                    className="flex items-center gap-2 text-sm"
                  >
                    <Checkbox
                      id="branding-attribution-visible"
                      checked={draft.attributionVisible}
                      disabled={!canUpdate}
                      onCheckedChange={(checked) =>
                        setDraft({
                          ...draft,
                          attributionVisible: checked === true,
                        })
                      }
                    />
                    Show attribution footer
                  </label>
                </div>
              </div>

              {canUpdate ? (
                <div>
                  <Button type="submit" disabled={saveBranding.isPending}>
                    {saveBranding.isPending
                      ? "Saving"
                      : "Save general settings"}
                  </Button>
                </div>
              ) : null}
            </form>
          ) : null}

          {canSsoList ? (
            <section className="flex flex-col gap-2 rounded-xl border p-3">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-semibold">
                  Authentication providers
                </h2>
                {canSsoCreate ? (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      setProviderEditor({ provider: null })
                      setProviderForm(providerDraft(null))
                    }}
                  >
                    Add provider
                  </Button>
                ) : null}
              </div>

              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Provider</TableHead>
                    <TableHead>Kind</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {(providers.data ?? []).map((provider: ProviderView) => (
                    <TableRow key={provider.id}>
                      <TableCell className="font-medium">
                        {provider.provider_id}
                      </TableCell>
                      <TableCell>{provider.kind}</TableCell>
                      <TableCell>
                        <Badge
                          variant={provider.enabled ? "default" : "outline"}
                        >
                          {provider.enabled ? "enabled" : "disabled"}
                        </Badge>
                      </TableCell>
                      <TableCell>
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
                                {provider.enabled ? "Disable" : "Enable"}
                              </Button>
                              <Button
                                variant="outline"
                                size="sm"
                                onClick={() => {
                                  setProviderEditor({ provider })
                                  setProviderForm(providerDraft(provider))
                                }}
                              >
                                Edit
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
                              Remove
                            </Button>
                          ) : null}
                        </div>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </section>
          ) : null}

          {providerEditor ? (
            <Dialog
              open
              onOpenChange={(open) => !open && setProviderEditor(null)}
            >
              <DialogContent className="max-w-lg">
                <DialogHeader>
                  <DialogTitle>
                    {providerEditor.provider
                      ? "Edit authentication provider"
                      : "Add authentication provider"}
                  </DialogTitle>
                  <DialogDescription>
                    Configure an OIDC, social, or organization-scoped provider.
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
                    <Label htmlFor="provider-client-secret">
                      Client secret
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
                    <Label htmlFor="provider-scopes">
                      Scopes (comma-separated)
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
                  <DialogFooter>
                    <Button type="submit" disabled={saveProvider.isPending}>
                      {saveProvider.isPending ? "Saving" : "Save provider"}
                    </Button>
                  </DialogFooter>
                </form>
              </DialogContent>
            </Dialog>
          ) : null}
        </TabsContent>
        <TabsContent value="ldap">
          <LdapSettingsTab />
        </TabsContent>
        <TabsContent value="throttle">
          <LoginThrottleSettingsTab />
        </TabsContent>
        <TabsContent value="support">
          <SupportAccessSettingsTab />
        </TabsContent>
      </Tabs>
    </div>
  )
}
