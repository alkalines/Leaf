import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import { toast } from "sonner"
import { type BrandingView, getBranding, updateBranding } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { useSession } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { ErrorAlert } from "./common"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
import { PanelRuntimeSettings } from "./runtime-settings"
import { LdapSettingsTab, LoginThrottleSettingsTab } from "./settings-security"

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

const THEMES = ["system", "light", "dark"] as const
const AVATAR_PROVIDERS = ["initials", "gravatar", "uploads"] as const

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
  const [draft, setDraft] = useState<BrandingDraft | null>(null)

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

  const failure = branding.error ?? saveBranding.error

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

      <PanelRuntimeSettings />
      <LdapSettingsTab />
      <LoginThrottleSettingsTab />
    </div>
  )
}
