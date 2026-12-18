import type { FormEvent } from "react"
import { SettingsGroup, SettingsRow } from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { useTranslation } from "@/lib/i18n"

/// One field of an extension's settings form, as the API returns it.
export type ExtensionSettingField = {
  key: string
  label: string
  default: string | null
  value: string
}

/// The settings form an administrator views and saves for one extension.
///
/// The parent owns the request; this form collects the current values and
/// reports them keyed by setting name.
export function ExtensionSettingsForm({
  extensionName,
  fields,
  disabled = false,
  saving = false,
  error = null,
  onSave,
}: {
  extensionName: string
  fields: ExtensionSettingField[]
  disabled?: boolean
  saving?: boolean
  error?: string | null
  onSave: (values: Record<string, string>) => void
}) {
  const { t } = useTranslation()
  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const data = new FormData(event.currentTarget)
    const values: Record<string, string> = {}
    for (const field of fields) {
      values[field.key] = String(data.get(field.key) ?? "")
    }
    onSave(values)
  }

  return (
    <form className="flex flex-col gap-4" onSubmit={handleSubmit}>
      <SettingsGroup
        title={t("admin.extensions.settingsTitle", {
          name: extensionName,
        })}
        description={t("admin.extensions.settingsDesc")}
      >
        {fields.length === 0 ? (
          <SettingsRow
            title={t("admin.extensions.noSettings")}
            description={t("admin.extensions.noSettingsDesc")}
          />
        ) : (
          fields.map((field) => (
            <SettingsRow
              key={field.key}
              title={field.label}
              description={
                field.default === null
                  ? undefined
                  : t("admin.extensions.defaultValue", {
                      value: field.default,
                    })
              }
              htmlFor={`extension-setting-${field.key}`}
            >
              <Input
                id={`extension-setting-${field.key}`}
                name={field.key}
                defaultValue={field.value}
                disabled={disabled || saving}
              />
            </SettingsRow>
          ))
        )}
      </SettingsGroup>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      {fields.length > 0 ? (
        <div className="flex justify-end">
          <Button type="submit" disabled={disabled || saving}>
            {saving
              ? t("common.savingDots")
              : t("admin.extensions.saveSettings")}
          </Button>
        </div>
      ) : null}
    </form>
  )
}
