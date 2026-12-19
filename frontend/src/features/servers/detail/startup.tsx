import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { Pencil } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import {
  getServerStartup,
  type StartupVariableView,
  updateServerDockerImage,
  updateServerStartup,
  updateServerStartupVariable,
} from "@/client"
import { ErrorAlert } from "@/components/admin/common"
import {
  PageHeader,
  SettingsGroup,
  SettingsRow,
  Surface,
} from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field, SelectInput, SelectOption } from "@/features/admin/kit"
import {
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable } from "@/features/admin/resource-table"
import { useServerAccess } from "@/features/servers/access"
import { toApiError } from "@/lib/api"

function localPage<T extends object>(
  items: T[],
  request: PageRequest,
  label: (item: T) => string,
): Page<T> {
  const filtered = filterItems(items, request.filter)
  const term = request.search?.trim().toLowerCase() ?? ""
  const matching =
    term === ""
      ? filtered
      : filtered.filter((item) => label(item).toLowerCase().includes(term))
  const start = (request.page - 1) * request.perPage

  return {
    data: matching.slice(start, start + request.perPage),
    meta: {
      page: request.page,
      per_page: request.perPage,
      total: matching.length,
    },
  }
}

/// A server's startup command, Docker image, and variables.
export function StartupPage({ serverId }: { serverId: string }) {
  const access = useServerAccess()
  const queryClient = useQueryClient()
  const [image, setImage] = useState("")
  const [startup, setStartup] = useState("")
  const [eggId, setEggId] = useState("")
  const [editingStartup, setEditingStartup] = useState(false)
  const [editingVariable, setEditingVariable] = useState(false)
  const [variableKey, setVariableKey] = useState("")
  const [variableValue, setVariableValue] = useState("")

  const startupQuery = useQuery({
    queryKey: ["server", serverId, "startup"],
    queryFn: async () => {
      try {
        const { data } = await getServerStartup({
          path: { id: serverId },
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
      queryKey: ["server", serverId, "startup"],
    })
  }

  const saveStartup = useMutation({
    mutationFn: async () => {
      await updateServerStartup({
        path: { id: serverId },
        body: {
          startup,
          egg_id: eggId.trim() === "" ? null : eggId.trim(),
        },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditingStartup(false)
      invalidate()
    },
  })

  const saveImage = useMutation({
    mutationFn: async () => {
      await updateServerDockerImage({
        path: { id: serverId },
        body: { docker_image: image },
        throwOnError: true,
      })
    },
    onSuccess: invalidate,
  })

  const saveVariable = useMutation({
    mutationFn: async () => {
      await updateServerStartupVariable({
        path: { id: serverId },
        body: { key: variableKey, value: variableValue },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      setEditingVariable(false)
      setVariableKey("")
      setVariableValue("")
      invalidate()
    },
  })

  const data = startupQuery.data
  const variables = data?.variables ?? []

  const columns = useMemo<ColumnDef<DataGridFeatures, StartupVariableView>[]>(
    () => [
      {
        id: "name",
        header: ({ column }) => (
          <DataGridColumnHeader title="Name" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.name}</span>
        ),
        minSize: 140,
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        id: "env_variable",
        header: ({ column }) => (
          <DataGridColumnHeader
            title="Environment"
            column={column}
            visibility
          />
        ),
        cell: ({ row }) => row.original.env_variable,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "value",
        header: ({ column }) => (
          <DataGridColumnHeader title="Value" column={column} visibility />
        ),
        cell: ({ row }) => row.original.value,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "user_editable",
        header: ({ column }) => (
          <DataGridColumnHeader title="Editable" column={column} visibility />
        ),
        cell: ({ row }) => (row.original.user_editable ? "Yes" : "No"),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  if (startupQuery.isError) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Startup"
          description="Startup command, Docker image, and variables for this server."
        />
        <ErrorAlert error={startupQuery.error} />
      </div>
    )
  }

  if (!data) {
    return (
      <div className="flex flex-col gap-4">
        <PageHeader
          title="Startup"
          description="Startup command, Docker image, and variables for this server."
        />
        <Surface className="p-4">
          <p className="text-sm text-muted-foreground">Loading startup</p>
        </Surface>
      </div>
    )
  }

  const failure = saveStartup.error ?? saveImage.error ?? saveVariable.error

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="Startup"
        description="Startup command, Docker image, and variables for this server."
      />
      <ErrorAlert error={failure} />
      <SettingsGroup
        title="Startup configuration"
        description="The image and command the node runs when the server starts."
      >
        <SettingsRow title="Resolved command">
          <code className="text-xs break-all">{data.resolved_startup}</code>
        </SettingsRow>
        <SettingsRow
          title="Docker image"
          description="One of the egg's allowed images."
          htmlFor="startup-image"
        >
          <div className="flex items-center gap-2">
            <SelectInput
              id="startup-image"
              value={image}
              onChange={setImage}
              className="w-56"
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
                size="sm"
                disabled={saveImage.isPending}
                onClick={() => saveImage.mutate()}
              >
                Save image
              </Button>
            ) : null}
          </div>
        </SettingsRow>
        <SettingsRow
          title="Startup command"
          description={startup || data.resolved_startup}
        >
          {access.can("startup.update") ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => {
                setStartup(data.startup ?? data.startup_commands[0] ?? "")
                setEggId(data.egg_id ?? "")
                setEditingStartup(true)
              }}
            >
              <Pencil className="size-3.5" />
              Edit startup
            </Button>
          ) : null}
        </SettingsRow>
      </SettingsGroup>

      <ResourceTable
        title="Variables"
        description="User-viewable startup variables."
        columns={columns}
        getRowId={(variable) => variable.env_variable}
        getRowLabel={(variable) => variable.name}
        queryKey={[
          "server",
          serverId,
          "startup",
          "variables",
          variables
            .map((variable) => `${variable.env_variable}:${variable.value}`)
            .join(","),
        ]}
        query={async (request) =>
          localPage(
            variables,
            request,
            (variable) =>
              `${variable.name} ${variable.env_variable} ${variable.value}`,
          )
        }
        searchPlaceholder="Search variables…"
        filters={[
          { key: "name", label: "Name", type: "text" },
          { key: "env_variable", label: "Environment", type: "text" },
          { key: "value", label: "Value", type: "text" },
          { key: "user_editable", label: "Editable", type: "boolean" },
        ]}
        showRowActions={false}
        empty="No user-viewable variables."
        actions={
          access.can("startup.update")
            ? [
                {
                  label: "Update variable",
                  icon: Pencil,
                  onClick: () => {
                    setVariableKey("")
                    setVariableValue("")
                    setEditingVariable(true)
                  },
                },
              ]
            : undefined
        }
      />

      <FormSheet
        open={editingStartup}
        onOpenChange={setEditingStartup}
        title="Edit startup"
        description="Choose the startup command or switch the egg."
        submitLabel="Save startup"
        pending={saveStartup.isPending}
        error={saveStartup.error}
        onSubmit={() => saveStartup.mutate()}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="startup-command">Startup command</Label>
          <SelectInput
            id="startup-command"
            value={startup}
            onChange={setStartup}
          >
            {data.startup_commands.map((command) => (
              <SelectOption key={command} value={command}>
                {command}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
        <Field
          id="startup-egg-id"
          label="Egg id (admin, optional)"
          value={eggId}
          onChange={setEggId}
        />
      </FormSheet>

      <FormSheet
        open={editingVariable}
        onOpenChange={setEditingVariable}
        title="Update variable"
        description="Change one user-editable startup variable."
        submitLabel="Update variable"
        pending={saveVariable.isPending}
        error={saveVariable.error}
        onSubmit={() => saveVariable.mutate()}
      >
        <Field
          id="startup-variable-key"
          label="Variable environment name"
          value={variableKey}
          onChange={setVariableKey}
          required
        />
        <Field
          id="startup-variable-value"
          label="Value"
          value={variableValue}
          onChange={setVariableValue}
        />
      </FormSheet>
    </div>
  )
}
