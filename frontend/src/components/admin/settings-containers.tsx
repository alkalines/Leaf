import type { PanelSettingsResponse, UpdatePanelSettings } from "@/client"
import { AdminPageHeader } from "@/components/admin/common"
import {
  ErrorAlert,
  LoadingText,
  SettingsGroup,
  SettingsRow,
} from "@/components/interface/primitives"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { usePanelSettingsDraft } from "@/features/admin/panel-settings"
import { useSession } from "@/features/sessions/hooks"

import { hasPermission } from "./permissions"

type ContainerDraft = {
  clientAllocationsEnabled: boolean
  clientDatabasesEnabled: boolean
  allocationCreationEnabled: boolean
  portRangeStart: string
  portRangeEnd: string
  editableServerDescriptions: boolean
  fileEditLimitMb: string
}

function containerDraft(data: PanelSettingsResponse): ContainerDraft {
  return {
    clientAllocationsEnabled: data.general.client_allocations_enabled,
    clientDatabasesEnabled: data.general.client_databases_enabled,
    allocationCreationEnabled: data.general.allocation_creation_enabled,
    portRangeStart: String(data.general.allocation_port_range.start),
    portRangeEnd: String(data.general.allocation_port_range.end),
    editableServerDescriptions: data.general.editable_server_descriptions,
    fileEditLimitMb: String(data.general.file_edit_limit_bytes / (1024 * 1024)),
  }
}

function containerBody(input: ContainerDraft): UpdatePanelSettings {
  return {
    client_allocations_enabled: input.clientAllocationsEnabled,
    client_databases_enabled: input.clientDatabasesEnabled,
    allocation_creation_enabled: input.allocationCreationEnabled,
    allocation_port_range: {
      start: Number(input.portRangeStart),
      end: Number(input.portRangeEnd),
    },
    editable_server_descriptions: input.editableServerDescriptions,
    file_edit_limit_bytes: Math.round(
      Number(input.fileEditLimitMb) * 1024 * 1024,
    ),
  }
}

/// Container and client runtime settings: allocations, databases, and server
/// behavior shared by containers and virtual machines.
export function AdminContainerSettingsScreen() {
  const account = useSession().data
  const canUpdate = account ? hasPermission(account, "settings update") : false
  const { settings, draft, setDraft, save, environmentLocked, isLocked } =
    usePanelSettingsDraft({
      toDraft: containerDraft,
      toBody: containerBody,
      savedMessage: "Container settings saved.",
      canUpdate,
    })

  function update(patch: Partial<ContainerDraft>) {
    setDraft((previous) => (previous ? { ...previous, ...patch } : previous))
  }

  const failure = settings.error ?? save.error

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Container Settings"
        description="Client allocations, databases, and server behavior."
      />
      <ErrorAlert error={failure} />

      {draft ? (
        <form
          className="flex flex-col gap-8"
          onSubmit={(event) => {
            event.preventDefault()
            save.mutate(draft)
          }}
        >
          <SettingsGroup
            title="Allocations"
            description="Client allocation access and the port range offered."
          >
            <SettingsRow
              title="Client allocations"
              description="Allow clients to add allocations."
              htmlFor="containers-client-allocations"
            >
              <Switch
                id="containers-client-allocations"
                aria-label="Client allocations enabled"
                checked={draft.clientAllocationsEnabled}
                disabled={isLocked("client_allocations_enabled")}
                onCheckedChange={(checked) =>
                  update({ clientAllocationsEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Allocation creation"
              description="Allow clients to create allocations in the configured range."
              htmlFor="containers-allocation-creation"
            >
              <Switch
                id="containers-allocation-creation"
                aria-label="Allocation creation enabled"
                checked={draft.allocationCreationEnabled}
                disabled={isLocked("allocation_creation_enabled")}
                onCheckedChange={(checked) =>
                  update({ allocationCreationEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Allocation port range"
              description="First and last port offered to clients."
              htmlFor="containers-port-range-start"
            >
              <div className="flex items-center gap-2">
                <Input
                  id="containers-port-range-start"
                  type="number"
                  aria-label="First port"
                  className="w-24"
                  value={draft.portRangeStart}
                  disabled={isLocked("allocation_port_range")}
                  onChange={(event) =>
                    update({ portRangeStart: event.target.value })
                  }
                />
                <span className="text-sm text-muted-foreground">to</span>
                <Input
                  aria-label="Last port"
                  type="number"
                  className="w-24"
                  value={draft.portRangeEnd}
                  disabled={isLocked("allocation_port_range")}
                  onChange={(event) =>
                    update({ portRangeEnd: event.target.value })
                  }
                />
              </div>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup
            title="Client and server behavior"
            description="Databases, server descriptions, and the file edit limit."
          >
            <SettingsRow
              title="Client databases"
              description="Allow clients to manage databases."
              htmlFor="containers-client-databases"
            >
              <Switch
                id="containers-client-databases"
                aria-label="Client databases enabled"
                checked={draft.clientDatabasesEnabled}
                disabled={isLocked("client_databases_enabled")}
                onCheckedChange={(checked) =>
                  update({ clientDatabasesEnabled: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="Editable server descriptions"
              description="Allow owners to edit server descriptions."
              htmlFor="containers-editable-descriptions"
            >
              <Switch
                id="containers-editable-descriptions"
                aria-label="Editable server descriptions enabled"
                checked={draft.editableServerDescriptions}
                disabled={isLocked("editable_server_descriptions")}
                onCheckedChange={(checked) =>
                  update({ editableServerDescriptions: checked })
                }
              />
            </SettingsRow>
            <SettingsRow
              title="File edit limit (MB)"
              description="Largest file readable in the file manager, in megabytes."
              htmlFor="containers-file-edit-limit"
            >
              <Input
                id="containers-file-edit-limit"
                type="number"
                className="w-32"
                value={draft.fileEditLimitMb}
                disabled={isLocked("file_edit_limit_bytes")}
                onChange={(event) =>
                  update({ fileEditLimitMb: event.target.value })
                }
              />
            </SettingsRow>
          </SettingsGroup>

          <div className="flex justify-end">
            <Button
              type="submit"
              disabled={environmentLocked || save.isPending}
            >
              {save.isPending ? "Saving..." : "Save container settings"}
            </Button>
          </div>
        </form>
      ) : (
        <LoadingText>Loading settings</LoadingText>
      )}
    </div>
  )
}
