import {
  assignRole,
  deleteRole,
  type RoleUpdateRequest,
  unassignRole,
  updateRole,
} from "@/client"

/// The generated role operations carry `{id}` and `{role_id}` in their URL
/// templates, but the current OpenAPI document omits those path parameters, so
/// the generated option types reject `path`. These wrappers pass the runtime
/// path through one seam until the document declares it.
export async function updateRoleById(id: string, body: RoleUpdateRequest) {
  const { data } = await updateRole({
    path: { id },
    body,
    throwOnError: true,
  } as unknown as Parameters<typeof updateRole>[0])

  return data
}

export async function deleteRoleById(id: string) {
  await deleteRole({
    path: { id },
    throwOnError: true,
  } as unknown as Parameters<typeof deleteRole>[0])
}

export async function assignRoleToUser(userId: string, roleId: string) {
  await assignRole({
    path: { id: userId },
    body: { role_id: roleId },
    throwOnError: true,
  } as unknown as Parameters<typeof assignRole>[0])
}

export async function unassignRoleFromUser(userId: string, roleId: string) {
  await unassignRole({
    path: { id: userId, role_id: roleId },
    throwOnError: true,
  } as unknown as Parameters<typeof unassignRole>[0])
}
