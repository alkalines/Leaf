import { useState } from "react"
import { getVirtAiSettings, saveVirtAiSettings } from "@/client"
import { SettingsGroup } from "@/components/interface/primitives"
import {
  Field,
  FormRow,
  SelectInput,
  SelectOption,
  useAction,
  useList,
  useText,
} from "@/features/admin/kit"

/// VirtAI assistant settings.
export function VirtAiSettings() {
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
    <SettingsGroup
      title="VirtAI"
      surfaceClassName="flex flex-col gap-4 p-4"
      error={virtai.error ?? saveAi.error}
    >
      {ai ? (
        <p className="text-sm text-muted-foreground">
          Current: {ai.provider} {ai.model}{" "}
          {ai.has_api_key ? "(key stored)" : "(no key)"}
        </p>
      ) : null}
      <FormRow
        submit="Save VirtAI"
        pending={saveAi.isPending}
        onSubmit={() => saveAi.mutate(undefined)}
      >
        <SelectInput
          id="ai-enabled"
          value={aiEnabled}
          onChange={setAiEnabled}
          ariaLabel="VirtAI enabled"
        >
          <SelectOption value="false">Disabled</SelectOption>
          <SelectOption value="true">Enabled</SelectOption>
        </SelectInput>
        <Field
          id="ai-provider"
          label="Provider"
          value={aiProvider}
          onChange={setAiProvider}
          required
        />
        <Field
          id="ai-model"
          label="Model"
          value={aiModel}
          onChange={setAiModel}
        />
        <Field
          id="ai-key"
          label="API key"
          type="password"
          value={aiKey}
          onChange={setAiKey}
        />
        <Field
          id="ai-endpoint"
          label="Endpoint"
          value={aiEndpoint}
          onChange={setAiEndpoint}
        />
        <Field
          id="ai-bot-name"
          label="Bot name"
          value={aiBotName}
          onChange={setAiBotName}
        />
        <SelectInput
          id="ai-byok"
          value={aiByok}
          onChange={setAiByok}
          ariaLabel="BYOK"
        >
          <SelectOption value="false">BYOK disabled</SelectOption>
          <SelectOption value="true">BYOK enabled</SelectOption>
        </SelectInput>
      </FormRow>
    </SettingsGroup>
  )
}
