import { useMutation, useQueryClient } from "@tanstack/react-query"
import type { ColumnDef } from "@tanstack/react-table"
import { CircleCheck, CircleX, Pencil, Plus, Trash2 } from "lucide-react"
import { useMemo, useState } from "react"
import { toast } from "sonner"
import {
  createSsoProvider,
  deleteSsoProvider,
  type ProviderView,
  setSsoProviderEnabled,
  updateSsoProvider,
} from "@/client"
import { AdminPageHeader, ErrorAlert } from "@/components/admin/common"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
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
import { FormSheet } from "@/features/admin/form-sheet"
import {
  fetchAllPages,
  filterItems,
  type Page,
  type PageRequest,
} from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"

type ProviderDraft = {
  kind: string
  providerId: string
  issuer: string
  clientId: string
  clientSecret: string
  scopes: string[]
  callbackUrl: string
  enabled: boolean
}

const PROVIDER_KINDS = ["social", "oidc"] as const

function providerDraft(provider: ProviderView | null): ProviderDraft {
  return {
    kind: provider?.kind === "oidc" ? "oidc" : "social",
    providerId: provider?.provider_id ?? "",
    issuer: provider?.issuer ?? "",
    clientId: provider?.client_id ?? "",
    clientSecret: "",
    scopes: provider?.scopes ?? [],
    callbackUrl: provider?.callback_url ?? "",
    enabled: provider?.enabled ?? false,
  }
}

function localPage<T extends object>(
  items: T[],
  request: PageRequest,
  label: (item: T) => string,
): Page<T> {
  const search = (request.search ?? "").trim().toLowerCase()
  const matching = filterItems(items, request.filter).filter(
    (item) => search === "" || label(item).toLowerCase().includes(search),
  )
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

/// Panel-wide social OAuth and OIDC sign-in providers. Organization-scoped
/// SSO providers live in organization settings.
export function AdminSocialLoginsScreen() {
  const queryClient = useQueryClient()
  const session = useSession()
  const account = session.data
  const canSsoList = account ? hasPermission(account, "sso list") : false
  const canSsoCreate = account ? hasPermission(account, "sso create") : false
  const canSsoUpdate = account ? hasPermission(account, "sso update") : false
  const canSsoDelete = account ? hasPermission(account, "sso delete") : false
  const [editor, setEditor] = useState<{
    provider: ProviderView | null
  } | null>(null)
  const [form, setForm] = useState<ProviderDraft>(providerDraft(null))
  const [deleting, setDeleting] = useState<ProviderView | null>(null)

  const saveProvider = useMutation({
    mutationFn: async (input: { id: string | null; draft: ProviderDraft }) => {
      const body = {
        kind: input.draft.kind,
        provider_id: input.draft.providerId,
        issuer: input.draft.issuer.trim() === "" ? null : input.draft.issuer,
        client_id: input.draft.clientId,
        client_secret: input.draft.clientSecret,
        scopes: input.draft.scopes,
        callback_url: input.draft.callbackUrl,
        enabled: input.draft.enabled,
        organization_id: null,
      }

      if (input.id === null) {
        const { data } = await createSsoProvider({
          body,
          throwOnError: true,
        })

        return data
      }

      const { data } = await updateSsoProvider({
        path: { id: input.id },
        body,
        throwOnError: true,
      })

      return data
    },
    onSuccess: () => {
      setEditor(null)
      toast.success("Social login saved.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const toggleProvider = useMutation({
    mutationFn: async (input: { id: string; enabled: boolean }) => {
      await setSsoProviderEnabled({
        path: { id: input.id },
        body: { enabled: input.enabled },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      toast.success("Social login updated.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const removeProvider = useMutation({
    mutationFn: async (id: string) => {
      await deleteSsoProvider({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      setDeleting(null)
      toast.success("Social login removed.")
      void queryClient.invalidateQueries({ queryKey: adminKeys.ssoProviders })
    },
  })

  const failure =
    saveProvider.error ?? toggleProvider.error ?? removeProvider.error

  const columns = useMemo<ColumnDef<DataGridFeatures, ProviderView>[]>(
    () => [
      {
        accessorKey: "provider_id",
        id: "provider",
        header: ({ column }) => (
          <DataGridColumnHeader title="Provider" column={column} visibility />
        ),
        cell: ({ row }) => (
          <span className="font-medium">{row.original.provider_id}</span>
        ),
        enableSorting: false,
        enableHiding: false,
        enableResizing: true,
      },
      {
        accessorKey: "kind",
        id: "kind",
        header: ({ column }) => (
          <DataGridColumnHeader title="Kind" column={column} visibility />
        ),
        cell: ({ row }) => row.original.kind,
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
      {
        id: "status",
        header: ({ column }) => (
          <DataGridColumnHeader title="Status" column={column} visibility />
        ),
        cell: ({ row }) => (
          <Badge variant={row.original.enabled ? "default" : "outline"}>
            {row.original.enabled ? "enabled" : "disabled"}
          </Badge>
        ),
        enableSorting: false,
        enableHiding: true,
        enableResizing: false,
      },
    ],
    [],
  )

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Social Logins"
        description="GitHub, Google, and other panel-wide sign-in providers. Organization SSO is configured in organization settings."
      />
      <ErrorAlert error={failure} />
      {canSsoList ? (
        <ResourceTable
          title="Providers"
          description="Panel-wide social OAuth and OIDC providers offered on the sign-in view."
          columns={columns}
          getRowId={(provider) => provider.id}
          getRowLabel={(provider) => `${provider.provider_id} ${provider.kind}`}
          queryKey={adminKeys.ssoProviders}
          query={async (request) => {
            const all = await fetchAllPages<ProviderView>(
              "/api/v1/sso/providers",
              { perPage: 200 },
            )
            const panelWide = all.filter(
              (provider) => provider.organization_id === null,
            )
            return localPage(
              panelWide,
              request,
              (provider) => `${provider.provider_id} ${provider.kind}`,
            )
          }}
          searchPlaceholder="Search providers…"
          filters={[
            { key: "provider_id", label: "Provider", type: "text" },
            { key: "kind", label: "Kind", type: "text" },
          ]}
          rowActions={(provider) => {
            const actions: RowAction[] = []
            if (canSsoUpdate) {
              actions.push({
                label: provider.enabled ? "Disable" : "Enable",
                icon: provider.enabled ? CircleX : CircleCheck,
                disabled: toggleProvider.isPending,
                onSelect: () => {
                  toggleProvider.mutate({
                    id: provider.id,
                    enabled: !provider.enabled,
                  })
                },
              })
              actions.push({
                label: "Edit",
                icon: Pencil,
                onSelect: () => {
                  setEditor({ provider })
                  setForm(providerDraft(provider))
                },
              })
            }
            if (canSsoDelete) {
              actions.push({
                label: "Remove",
                icon: Trash2,
                destructive: true,
                onSelect: () => setDeleting(provider),
              })
            }
            return actions
          }}
          actions={
            canSsoCreate
              ? [
                  {
                    label: "Add provider",
                    icon: Plus,
                    variant: "outline",
                    onClick: () => {
                      setEditor({ provider: null })
                      setForm(providerDraft(null))
                    },
                  },
                ]
              : undefined
          }
        />
      ) : null}

      <FormSheet
        open={editor !== null}
        onOpenChange={(open) => {
          if (!open) setEditor(null)
        }}
        title={editor?.provider ? "Edit provider" : "Add provider"}
        description="Configure a panel-wide social OAuth or OIDC sign-in provider."
        submitLabel="Save provider"
        pending={saveProvider.isPending}
        error={saveProvider.error}
        onSubmit={() => {
          if (editor) {
            saveProvider.mutate({
              id: editor.provider?.id ?? null,
              draft: form,
            })
          }
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-kind">Kind</Label>
          <Select
            value={form.kind}
            onValueChange={(value) => setForm({ ...form, kind: value })}
          >
            <SelectTrigger id="social-kind" className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PROVIDER_KINDS.map((kind) => (
                <SelectItem key={kind} value={kind}>
                  {kind}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-provider-id">Provider id</Label>
          <Input
            id="social-provider-id"
            required
            placeholder="github"
            value={form.providerId}
            onChange={(event) =>
              setForm({ ...form, providerId: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-issuer">Issuer URL</Label>
          <Input
            id="social-issuer"
            value={form.issuer}
            onChange={(event) =>
              setForm({ ...form, issuer: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-client-id">Client id</Label>
          <Input
            id="social-client-id"
            required
            value={form.clientId}
            onChange={(event) =>
              setForm({ ...form, clientId: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-client-secret">Client secret</Label>
          <Input
            id="social-client-secret"
            type="password"
            required
            value={form.clientSecret}
            onChange={(event) =>
              setForm({ ...form, clientSecret: event.target.value })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="social-callback-url">Callback URL</Label>
          <Input
            id="social-callback-url"
            required
            value={form.callbackUrl}
            onChange={(event) =>
              setForm({ ...form, callbackUrl: event.target.value })
            }
          />
        </div>
        <MultiValueInput
          id="social-scopes"
          label="Scopes"
          value={form.scopes}
          onChange={(scopes) => setForm({ ...form, scopes })}
          placeholder="Add scope…"
        />
        <label
          htmlFor="social-enabled"
          className="flex items-center gap-2 text-sm"
        >
          <Switch
            id="social-enabled"
            checked={form.enabled}
            onCheckedChange={(checked) =>
              setForm({ ...form, enabled: checked })
            }
          />
          Enable provider
        </label>
      </FormSheet>

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove provider</AlertDialogTitle>
            <AlertDialogDescription>
              Remove {deleting?.provider_id}? Accounts that sign in through it
              lose that method.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removeProvider.isPending}
              onClick={() => {
                if (deleting) {
                  removeProvider.mutate(deleting.id)
                }
              }}
            >
              Remove
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
