import { useState } from "react"
import type { NodeView, RoleView } from "@/client"
import {
  type PermissionGroup,
  PermissionList,
} from "@/components/interface/permission-list"
import { ErrorAlert } from "@/components/interface/primitives"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"

import { NodeRestrictionField } from "./node-restriction-field"

export type RoleDraft = {
  name: string
  permissions: string[]
  nodeIds: string[]
}

export type RoleEditorSheetProps = {
  role: RoleView | null
  open: boolean
  onOpenChange: (open: boolean) => void
  groups: PermissionGroup[]
  permissionsLoading: boolean
  permissionsError?: unknown
  nodes: NodeView[]
  nodesLoading: boolean
  nodesError?: unknown
  pending: boolean
  error?: unknown
  onSubmit: (draft: RoleDraft) => void
}

/// The create and edit sheet for an admin role: name, grouped permissions,
/// and the node restriction selector.
export function RoleEditorSheet({
  role,
  open,
  onOpenChange,
  groups,
  permissionsLoading,
  permissionsError,
  nodes,
  nodesLoading,
  nodesError,
  pending,
  error,
  onSubmit,
}: RoleEditorSheetProps) {
  const [name, setName] = useState(role?.name ?? "")
  const [permissions, setPermissions] = useState<string[]>(
    role?.permissions ?? [],
  )
  const [nodeIds, setNodeIds] = useState<string[]>(role?.node_ids ?? [])

  return (
    <FormSheet
      open={open}
      onOpenChange={onOpenChange}
      title={role ? "Edit role" : "New role"}
      description="Name the role, choose its permissions, and optionally restrict it to nodes."
      submitLabel="Save"
      pending={pending}
      error={error}
      onSubmit={() => onSubmit({ name, permissions, nodeIds })}
    >
      <Field id="role-name" label="Name">
        <Input
          id="role-name"
          required
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
      </Field>

      <div className="flex flex-col gap-1.5">
        <Label>Permissions</Label>
        {permissionsLoading ? (
          <p className="text-sm text-muted-foreground">Loading permissions…</p>
        ) : (
          <PermissionList
            idPrefix={role ? `edit-role-${role.id}` : "new-role"}
            groups={groups}
            selected={permissions}
            onChange={setPermissions}
          />
        )}
        <ErrorAlert error={permissionsError} />
      </div>

      <div className="flex flex-col gap-1.5">
        <NodeRestrictionField
          id="role-node-restriction"
          label="Node restriction"
          nodes={nodes}
          selected={nodeIds}
          onChange={setNodeIds}
          loading={nodesLoading}
        />
        <p className="text-xs text-muted-foreground">
          Leave empty for unrestricted access. Pick a region to add every node
          in that location.
        </p>
        <ErrorAlert error={nodesError} />
      </div>
    </FormSheet>
  )
}
