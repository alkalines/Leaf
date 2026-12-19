import { useMutation, useQueryClient } from "@tanstack/react-query"
import { useState } from "react"
import { toast } from "sonner"
import { type RoleView, type UserView, updateUser } from "@/client"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { keys } from "@/lib/api"
import { useTranslation } from "@/lib/i18n"
import { ErrorAlert } from "./common"
import { assignRoleToUser, unassignRoleFromUser } from "./role-sdk"

type EditDraft = {
  email: string
  username: string
  isAdmin: boolean
  externallyManaged: boolean
}

export type EditUserDialogProps = {
  user: UserView
  roles: RoleView[]
  canUpdate: boolean
  canAssign: boolean
  onClose: () => void
}

/// Edit a user's profile, roles, administrator capability, and managed state.
export function EditUserDialog({
  user,
  roles,
  canUpdate,
  canAssign,
  onClose,
}: EditUserDialogProps) {
  const queryClient = useQueryClient()
  const { t } = useTranslation()
  const [draft, setDraft] = useState<EditDraft>(() => ({
    email: user.email,
    username: user.username ?? "",
    isAdmin: user.is_admin,
    externallyManaged: user.externally_managed,
  }))
  const [roleId, setRoleId] = useState("")

  const saveAccount = useMutation({
    mutationFn: async () => {
      const { data } = await updateUser({
        path: { id: user.id },
        body: {
          email: draft.email,
          username: draft.username.trim() === "" ? undefined : draft.username,
          is_admin: draft.isAdmin,
          externally_managed: draft.externallyManaged,
        },
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      toast.success(t("admin.users.updated"))
      onClose()
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const assign = useMutation({
    mutationFn: async (roleId: string) => {
      await assignRoleToUser(user.id, roleId)
    },
    onSuccess: () => {
      setRoleId("")
      toast.success(t("admin.users.roleAssigned"))
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const unassign = useMutation({
    mutationFn: async (roleId: string) => {
      await unassignRoleFromUser(user.id, roleId)
    },
    onSuccess: () => {
      toast.success(t("admin.users.roleRemoved"))
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const failure = saveAccount.error ?? assign.error ?? unassign.error
  const roleByName = new Map(roles.map((role) => [role.name, role]))
  const availableRoles = roles.filter(
    (role) => !role.built_in && !user.roles.includes(role.name),
  )

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{t("admin.users.editAccount")}</DialogTitle>
          <DialogDescription>
            {t("admin.users.editAccountDesc", { email: user.email })}
          </DialogDescription>
        </DialogHeader>
        <ErrorAlert error={failure} />
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault()
            if (!canUpdate) return
            saveAccount.mutate()
          }}
        >
          {canUpdate ? (
            <>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="edit-user-email">{t("common.email")}</Label>
                <Input
                  id="edit-user-email"
                  type="email"
                  required
                  value={draft.email}
                  onChange={(event) =>
                    setDraft({ ...draft, email: event.target.value })
                  }
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="edit-user-username">
                  {t("common.username")}
                </Label>
                <Input
                  id="edit-user-username"
                  value={draft.username}
                  onChange={(event) =>
                    setDraft({ ...draft, username: event.target.value })
                  }
                />
              </div>
              <div className="flex flex-col gap-3 rounded-lg border p-3">
                <div className="flex items-center justify-between gap-3">
                  <div className="flex flex-col">
                    <Label htmlFor="edit-user-admin">
                      {t("admin.users.administratorLabel")}
                    </Label>
                    <span className="text-xs text-muted-foreground">
                      {t("admin.users.administratorDesc")}
                    </span>
                  </div>
                  <Switch
                    id="edit-user-admin"
                    aria-label={t("admin.users.administratorLabel")}
                    checked={draft.isAdmin}
                    onCheckedChange={(checked) =>
                      setDraft({ ...draft, isAdmin: checked })
                    }
                  />
                </div>
                <div className="flex items-center justify-between gap-3">
                  <div className="flex flex-col">
                    <Label htmlFor="edit-user-managed">
                      {t("admin.users.externallyManaged")}
                    </Label>
                    <span className="text-xs text-muted-foreground">
                      {t("admin.users.externallyManagedDesc")}
                    </span>
                  </div>
                  <Switch
                    id="edit-user-managed"
                    aria-label={t("admin.users.externallyManaged")}
                    checked={draft.externallyManaged}
                    onCheckedChange={(checked) =>
                      setDraft({ ...draft, externallyManaged: checked })
                    }
                  />
                </div>
              </div>
            </>
          ) : null}

          {canAssign ? (
            <div className="flex flex-col gap-2">
              <p className="text-sm font-medium">{t("common.roles")}</p>
              <div className="flex flex-wrap gap-1.5">
                {user.roles.length === 0 ? (
                  <span className="text-xs text-muted-foreground">
                    {t("admin.users.noRoles")}
                  </span>
                ) : (
                  user.roles.map((role) => {
                    const resolved = roleByName.get(role)
                    return (
                      <Button
                        key={role}
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={!resolved || unassign.isPending}
                        onClick={() => {
                          if (!resolved) return
                          unassign.mutate(resolved.id)
                        }}
                      >
                        {t("admin.users.removeRole", { role })}
                      </Button>
                    )
                  })
                )}
              </div>
              <div className="flex items-end gap-2">
                <div className="flex flex-1 flex-col gap-1.5">
                  <Label htmlFor="edit-user-role">
                    {t("admin.users.addRole")}
                  </Label>
                  <Select value={roleId} onValueChange={setRoleId}>
                    <SelectTrigger id="edit-user-role" className="w-full">
                      <SelectValue placeholder={t("admin.access.pickRole")} />
                    </SelectTrigger>
                    <SelectContent>
                      {availableRoles.map((role) => (
                        <SelectItem key={role.id} value={role.id}>
                          {role.name}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                <Button
                  type="button"
                  variant="outline"
                  disabled={roleId === "" || assign.isPending}
                  onClick={() => assign.mutate(roleId)}
                >
                  {t("admin.users.assign")}
                </Button>
              </div>
            </div>
          ) : null}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {t("common.close")}
            </Button>
            {canUpdate ? (
              <Button type="submit" disabled={saveAccount.isPending}>
                {saveAccount.isPending ? t("common.saving") : t("common.save")}
              </Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
