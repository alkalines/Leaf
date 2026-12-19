import { KeyRound, MoreHorizontal, Pencil, Trash2 } from "lucide-react"
import type { UserView } from "@/client"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { useTranslation } from "@/lib/i18n"

export type UserRowActionsProps = {
  user: UserView
  canEdit: boolean
  canReset: boolean
  canDelete: boolean
  onEdit: (user: UserView) => void
  onReset: (user: UserView) => void
  onDelete: (user: UserView) => void
}

/// Overflow menu at the end of an admin user row.
export function UserRowActions({
  user,
  canEdit,
  canReset,
  canDelete,
  onEdit,
  onReset,
  onDelete,
}: UserRowActionsProps) {
  const { t } = useTranslation()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={t("common.actionsFor", { email: user.email })}
        >
          <MoreHorizontal className="size-4" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {canEdit ? (
          <DropdownMenuItem onClick={() => onEdit(user)}>
            <Pencil className="text-muted-foreground" />
            {t("common.edit")}
          </DropdownMenuItem>
        ) : null}
        {canReset ? (
          <DropdownMenuItem onClick={() => onReset(user)}>
            <KeyRound className="text-muted-foreground" />
            {t("admin.users.resetPassword")}
          </DropdownMenuItem>
        ) : null}
        {canDelete ? (
          <DropdownMenuItem
            variant="destructive"
            onClick={() => onDelete(user)}
          >
            <Trash2 />
            {t("common.delete")}
          </DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
