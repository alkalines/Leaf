import type { PanelSettingsResponse, UpdatePanelSettings } from "@/client"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { SelectInput, SelectOption } from "@/features/admin/kit"

export type PreferencesDraft = {
  displayUnits: string
  displayWidth: string
  navigationLayout: string
  defaultLanguage: string
}

export function preferencesDraft(
  data: PanelSettingsResponse,
): PreferencesDraft {
  return {
    displayUnits: data.general.display_units,
    displayWidth: data.general.display_width,
    navigationLayout: data.general.navigation_layout,
    defaultLanguage: data.general.default_language,
  }
}

export function preferencesBody(input: PreferencesDraft): UpdatePanelSettings {
  return {
    display_units: input.displayUnits,
    display_width: input.displayWidth,
    navigation_layout: input.navigationLayout,
    default_language: input.defaultLanguage,
  }
}

/// Display and navigation fields owned by the Panel Settings save form.
export function PanelPreferencesFields({
  draft,
  onChange,
  isLocked,
}: {
  draft: PreferencesDraft
  onChange: (patch: Partial<PreferencesDraft>) => void
  isLocked: (key: string) => boolean
}) {
  return (
    <SettingsGroup
      title="Display and navigation"
      description="Storage units, content width, primary navigation, and default language."
    >
      <SettingsRow
        title="Display units"
        description="Binary or decimal storage prefixes."
        htmlFor="preferences-display-units"
      >
        <SelectInput
          id="preferences-display-units"
          value={draft.displayUnits}
          onChange={(value) => onChange({ displayUnits: value })}
          disabled={isLocked("display_units")}
          className="w-44"
        >
          <SelectOption value="binary">Binary</SelectOption>
          <SelectOption value="decimal">Decimal</SelectOption>
        </SelectInput>
      </SettingsRow>
      <SettingsRow
        title="Display width"
        description="Normal or wide content layout."
        htmlFor="preferences-display-width"
      >
        <SelectInput
          id="preferences-display-width"
          value={draft.displayWidth}
          onChange={(value) => onChange({ displayWidth: value })}
          disabled={isLocked("display_width")}
          className="w-44"
        >
          <SelectOption value="normal">Normal</SelectOption>
          <SelectOption value="wide">Wide</SelectOption>
        </SelectInput>
      </SettingsRow>
      <SettingsRow
        title="Navigation layout"
        description="Side or top primary navigation."
        htmlFor="preferences-navigation-layout"
      >
        <SelectInput
          id="preferences-navigation-layout"
          value={draft.navigationLayout}
          onChange={(value) => onChange({ navigationLayout: value })}
          disabled={isLocked("navigation_layout")}
          className="w-44"
        >
          <SelectOption value="side">Side</SelectOption>
          <SelectOption value="top">Top</SelectOption>
        </SelectInput>
      </SettingsRow>
      <SettingsRow
        title="Default language"
        description="Language anonymous visitors and accounts without a preference see."
        htmlFor="preferences-default-language"
      >
        <SelectInput
          id="preferences-default-language"
          value={draft.defaultLanguage}
          onChange={(value) => onChange({ defaultLanguage: value })}
          disabled={isLocked("default_language")}
          className="w-48"
        >
          <SelectOption value="en-US">English</SelectOption>
          <SelectOption value="pt-BR">Portuguese (Brazil)</SelectOption>
        </SelectInput>
      </SettingsRow>
    </SettingsGroup>
  )
}
