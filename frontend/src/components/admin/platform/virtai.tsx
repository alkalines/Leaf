import { useState } from "react"
import { getVirtAiSettings, saveVirtAiSettings } from "@/client"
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
import { useTranslation } from "@/lib/i18n"

/// VirtAI assistant settings.
export function VirtAiSettings() {
  const { t } = useTranslation()
  const virtai = useList(["platform", "virtai"], async () => {
    const { data } = await getVirtAiSettings({ throwOnError: true })

    return data ? [data] : []
  })
  const invalidate = [["platform", "virtai"]]
  const [aiEnabled, setAiEnabled] = useState("false")
  const [aiProvider, setAiProvider] = useText("openai")
  const [aiModel, setAiModel] = useText()
  const [aiKey, setAiKey] = useText()
  const [aiEndpoint, setAiEndpoint] = useText()
  const [aiBotName, setAiBotName] = useText()
  const [aiByok, setAiByok] = useState("false")
  const saveAi = useAction(async () => {
    await saveVirtAiSettings({
      body: {
        enabled: aiEnabled === "true",
        provider: aiProvider,
        model: aiModel,
        api_key: aiKey === "" ? null : aiKey,
        endpoint: aiEndpoint === "" ? null : aiEndpoint,
        bot_name: aiBotName,
        allow_byok: aiByok === "true",
      },
      throwOnError: true,
    })
  }, invalidate)
  const ai = virtai.data?.[0]

  return (
    <Section
      title={t("admin.platform.virtai")}
      error={virtai.error ?? saveAi.error}
    >
      {ai ? (
        <p className="text-sm text-muted-foreground">
          {t("admin.platform.virtaiCurrent", {
            provider: ai.provider,
            model: ai.model,
            keyState: ai.has_api_key
              ? t("admin.platform.virtaiKeyStored")
              : t("admin.platform.virtaiNoKey"),
          })}
        </p>
      ) : null}
      <FormRow
        submit={t("admin.platform.saveVirtai")}
        pending={saveAi.isPending}
        onSubmit={() => saveAi.mutate(undefined)}
      >
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="ai-enabled"
            value={aiEnabled}
            onChange={setAiEnabled}
            ariaLabel={t("admin.platform.virtaiEnabled")}
          >
            <SelectOption value="false">{t("common.disabled")}</SelectOption>
            <SelectOption value="true">{t("common.enabled")}</SelectOption>
          </SelectInput>
        </div>
        <Field
          id="ai-provider"
          label={t("admin.platform.provider")}
          value={aiProvider}
          onChange={setAiProvider}
          required
        />
        <Field
          id="ai-model"
          label={t("admin.platform.model")}
          value={aiModel}
          onChange={setAiModel}
        />
        <Field
          id="ai-key"
          label={t("admin.platform.apiKey")}
          type="password"
          value={aiKey}
          onChange={setAiKey}
        />
        <Field
          id="ai-endpoint"
          label={t("admin.platform.endpoint")}
          value={aiEndpoint}
          onChange={setAiEndpoint}
        />
        <Field
          id="ai-bot-name"
          label={t("admin.platform.botName")}
          value={aiBotName}
          onChange={setAiBotName}
        />
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="ai-byok"
            value={aiByok}
            onChange={setAiByok}
            ariaLabel={t("admin.platform.byok")}
          >
            <SelectOption value="false">
              {t("admin.platform.byokDisabled")}
            </SelectOption>
            <SelectOption value="true">
              {t("admin.platform.byokEnabled")}
            </SelectOption>
          </SelectInput>
        </div>
      </FormRow>
    </Section>
  )
}
