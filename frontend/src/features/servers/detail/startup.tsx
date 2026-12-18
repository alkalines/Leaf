import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useEffect, useState } from "react"
import type { ServerView } from "@/client"
import {
  getServerStartup,
  updateServerDockerImage,
  updateServerStartup,
  updateServerStartupVariable,
} from "@/client"
import { Button } from "@/components/ui/button"
import {
  DataTable,
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useText,
} from "@/features/admin/kit"
import { useServerAccess } from "@/features/servers/access"
import { errorMessage } from "@/features/sessions/hooks"
import { toApiError } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"

/// A server's startup command, Docker image, and variables.
export function StartupTab({ server }: { server: ServerView }) {
  const access = useServerAccess()
  const { t } = useTranslation()
  const queryClient = useQueryClient()
  const [image, setImage] = useState("")
  const [startup, setStartup] = useState("")
  const [eggId, setEggId] = useText()
  const [variableKey, setVariableKey] = useText()
  const [variableValue, setVariableValue] = useText()

  const startupQuery = useQuery({
    queryKey: ["server", server.id, "startup"],
    queryFn: async () => {
      try {
        const { data } = await getServerStartup({
          path: { id: server.id },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  useEffect(() => {
    const data = startupQuery.data
    if (!data) {
      return
    }
    setImage(data.image)
    setStartup(data.startup ?? data.startup_commands[0] ?? "")
  }, [startupQuery.data])

  const invalidate = () => {
    void queryClient.invalidateQueries({
      queryKey: ["server", server.id, "startup"],
    })
  }
  const saveStartup = useMutation({
    mutationFn: async () => {
      await updateServerStartup({
        path: { id: server.id },
        body: {
          startup,
          egg_id: eggId.trim() === "" ? null : eggId.trim(),
        },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })
  const saveImage = useMutation({
    mutationFn: async () => {
      await updateServerDockerImage({
        path: { id: server.id },
        body: { docker_image: image },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })
  const saveVariable = useMutation({
    mutationFn: async () => {
      await updateServerStartupVariable({
        path: { id: server.id },
        body: { key: variableKey, value: variableValue },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const data = startupQuery.data
  const failure =
    startupQuery.error ??
    saveStartup.error ??
    saveImage.error ??
    saveVariable.error

  return (
    <div className="flex flex-col gap-4">
      <Section title={t("servers.startup.title")} error={failure}>
        {data ? (
          <>
            <p className="text-sm">
              {t("servers.startup.resolved")}{" "}
              <code className="text-xs">{data.resolved_startup}</code>
            </p>
            <div className="flex flex-col gap-1.5">
              <label htmlFor="startup-image" className="text-sm font-medium">
                {t("servers.startup.dockerImage")}
              </label>
              <div className="flex flex-wrap items-end gap-2">
                <SelectInput
                  id="startup-image"
                  value={image}
                  onChange={setImage}
                  className="w-72"
                >
                  {data.images.map((entry) => (
                    <SelectOption key={entry} value={entry}>
                      {entry}
                    </SelectOption>
                  ))}
                </SelectInput>
                {access.can("startup.docker-image") ? (
                  <Button
                    type="button"
                    disabled={saveImage.isPending}
                    onClick={() => saveImage.mutate(undefined)}
                  >
                    {t("servers.startup.saveImage")}
                  </Button>
                ) : null}
              </div>
            </div>
            <div className="flex flex-col gap-1.5">
              <label htmlFor="startup-command" className="text-sm font-medium">
                {t("servers.startup.command")}
              </label>
              <div className="flex flex-wrap items-end gap-2">
                <SelectInput
                  id="startup-command"
                  value={startup}
                  onChange={setStartup}
                  className="w-72"
                >
                  {data.startup_commands.map((command) => (
                    <SelectOption key={command} value={command}>
                      {command}
                    </SelectOption>
                  ))}
                </SelectInput>
                {access.can("startup.update") ? (
                  <>
                    <Field
                      id="startup-egg-id"
                      label={t("servers.startup.eggId")}
                      value={eggId}
                      onChange={setEggId}
                    />
                    <Button
                      type="button"
                      disabled={saveStartup.isPending}
                      onClick={() => saveStartup.mutate(undefined)}
                    >
                      {t("servers.startup.saveStartup")}
                    </Button>
                  </>
                ) : null}
              </div>
            </div>
            <DataTable
              rows={data.variables}
              rowKey={(row) => row.env_variable}
              empty={t("servers.startup.noVariables")}
              columns={[
                { header: t("common.name"), render: (row) => row.name },
                {
                  header: t("common.environment"),
                  render: (row) => row.env_variable,
                },
                { header: t("common.value"), render: (row) => row.value },
                {
                  header: t("servers.startup.editable"),
                  render: (row) =>
                    row.user_editable ? t("common.yes") : t("common.no"),
                },
              ]}
            />
          </>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t("servers.startup.loading")}
          </p>
        )}
        {access.can("startup.update") ? (
          <FormRow
            submit={t("servers.startup.updateVariable")}
            pending={saveVariable.isPending}
            onSubmit={() => saveVariable.mutate(undefined)}
          >
            <Field
              id="startup-variable-key"
              label={t("servers.startup.variableEnv")}
              value={variableKey}
              onChange={setVariableKey}
              required
            />
            <Field
              id="startup-variable-value"
              label={t("common.value")}
              value={variableValue}
              onChange={setVariableValue}
            />
          </FormRow>
        ) : null}
        {failure ? (
          <p role="alert" className="text-sm text-destructive">
            {errorMessage(failure)}
          </p>
        ) : null}
      </Section>
    </div>
  )
}
