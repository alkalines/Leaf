import { Checkbox } from "@/components/ui/checkbox"

const ACRONYMS: Record<string, true> = {
  api: true,
  dns: true,
  ip: true,
  sso: true,
  vpc: true,
}

/// Format a hyphenated permission token as a short label ("ip-pool" → "IP Pool").
export function formatPermissionLabel(token: string): string {
  return token
    .split("-")
    .filter((part) => part !== "")
    .map((part) =>
      ACRONYMS[part.toLowerCase()]
        ? part.toUpperCase()
        : part.charAt(0).toUpperCase() + part.slice(1),
    )
    .join(" ")
}

/// The action portion of an admin permission ("node reset-password" → "Reset Password").
export function formatAdminPermission(
  permission: string,
  resource: string,
): string {
  const prefix = `${resource} `
  const action = permission.startsWith(prefix)
    ? permission.slice(prefix.length)
    : permission

  return formatPermissionLabel(action)
}

/// The action portion of a server permission ("database.view-password" → "View Password").
export function formatServerPermission(permission: string): string {
  const dot = permission.indexOf(".")
  const action = dot === -1 ? permission : permission.slice(dot + 1)

  return formatPermissionLabel(action)
}

export type PermissionOption = {
  value: string
  label: string
}

export type PermissionGroup = {
  id: string
  label: string
  permissions: PermissionOption[]
}

/// Select permissions grouped as a nested checklist, with each group checkbox
/// toggling every permission in that group.
export function PermissionList({
  groups,
  selected,
  onChange,
  idPrefix = "permissions",
}: {
  groups: PermissionGroup[]
  selected: string[]
  onChange: (next: string[]) => void
  idPrefix?: string
}) {
  if (groups.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">No permissions available.</p>
    )
  }

  const selectedSet = new Set(selected)

  const setValues = (values: string[], checked: boolean) => {
    const next = new Set(selected)

    for (const value of values) {
      if (checked) {
        next.add(value)
      } else {
        next.delete(value)
      }
    }

    onChange([...next])
  }

  return (
    <div className="flex flex-col gap-2">
      {groups.map((group) => {
        const values = group.permissions.map((permission) => permission.value)
        const count = values.filter((value) => selectedSet.has(value)).length
        const all = values.length > 0 && count === values.length
        const some = count > 0 && !all
        const allId = `${idPrefix}-${group.id}-all`

        return (
          <fieldset key={group.id} className="rounded-md border p-0">
            <legend className="sr-only">{group.label}</legend>
            <div className="flex items-center justify-between gap-2 p-3">
              <label
                htmlFor={allId}
                className="flex items-center gap-2 text-sm font-medium"
              >
                <Checkbox
                  id={allId}
                  checked={all ? true : some ? "indeterminate" : false}
                  onCheckedChange={(checked) =>
                    setValues(values, checked === true)
                  }
                />
                {group.label}
              </label>
              <span className="inline-flex h-5 min-w-5 items-center justify-center rounded-sm border bg-background px-1.5 text-[11px] font-medium tabular-nums text-muted-foreground">
                {count}
              </span>
            </div>
            <div className="grid gap-2 border-t p-3 pl-8 sm:grid-cols-2">
              {group.permissions.map((permission) => {
                const id = `${idPrefix}-${group.id}-${permission.value.replaceAll(/[^a-zA-Z0-9]+/g, "-")}`

                return (
                  <label
                    key={permission.value}
                    htmlFor={id}
                    className="flex items-center gap-2 text-sm"
                  >
                    <Checkbox
                      id={id}
                      checked={selectedSet.has(permission.value)}
                      onCheckedChange={(checked) =>
                        setValues([permission.value], checked === true)
                      }
                    />
                    {permission.label}
                  </label>
                )
              })}
            </div>
          </fieldset>
        )
      })}
    </div>
  )
}
