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
import { AdminPageHeader } from "@/components/admin/common"
import { ConfirmDialog } from "@/components/interface/confirm-dialog"
import { MultiValueInput } from "@/components/interface/multi-value-input"
import { ErrorAlert } from "@/components/interface/primitives"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { activeStatusTone, StatusBadge } from "@/components/ui/badge"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { tableColumns } from "@/features/admin/columns"
import { FormSheet } from "@/features/admin/form-sheet"
import { Field } from "@/features/admin/kit"
import { clientPage, fetchAllPages } from "@/features/admin/query"
import { ResourceTable, type RowAction } from "@/features/admin/resource-table"
import { useSession } from "@/features/sessions/hooks"
import { hasPermission } from "./permissions"
import { adminKeys } from "./query-keys"
import { LdapSettings } from "./settings-ldap"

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

/// Panel-wide sign-in methods: social OAuth and OIDC providers plus LDAP
/// directory authentication. Organization-scoped SSO lives in organization
/// settings.
export function AdminAuthenticationScreen() {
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
    () =>
      tableColumns<ProviderView>([
        {
          id: "provider",
          accessorKey: "provider_id",
          title: "Provider",
          cell: (row) => <span className="font-medium">{row.provider_id}</span>,
          primary: true,
        },
        {
          id: "kind",
          accessorKey: "kind",
          title: "Kind",
          cell: (row) => row.kind,
        },
        {
          id: "status",
          title: "Status",
          cell: (row) => (
            <StatusBadge tone={activeStatusTone(row.enabled)}>
              {row.enabled ? "enabled" : "disabled"}
            </StatusBadge>
          ),
        },
      ]),
    [],
  )

  return (
    <div className="flex flex-col gap-8">
      <AdminPageHeader
        title="Authentication"
        description="Panel-wide social OAuth, OIDC, and LDAP directory sign-in. Organization SSO is configured in organization settings."
      />
      <ErrorAlert error={failure} />
      {canSsoList ? (
        <ResourceTable
          title="Social providers"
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
            return clientPage(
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

      {account && hasPermission(account, "sso view") ? <LdapSettings /> : null}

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
        <Field id="social-kind" label="Kind">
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
        </Field>
        <Field id="social-provider-id" label="Provider id">
          <Input
            id="social-provider-id"
            required
            placeholder="github"
            value={form.providerId}
            onChange={(event) =>
              setForm({ ...form, providerId: event.target.value })
            }
          />
        </Field>
        <Field id="social-issuer" label="Issuer URL">
          <Input
            id="social-issuer"
            value={form.issuer}
            onChange={(event) =>
              setForm({ ...form, issuer: event.target.value })
            }
          />
        </Field>
        <Field id="social-client-id" label="Client id">
          <Input
            id="social-client-id"
            required
            value={form.clientId}
            onChange={(event) =>
              setForm({ ...form, clientId: event.target.value })
            }
          />
        </Field>
        <Field id="social-client-secret" label="Client secret">
          <Input
            id="social-client-secret"
            type="password"
            required
            value={form.clientSecret}
            onChange={(event) =>
              setForm({ ...form, clientSecret: event.target.value })
            }
          />
        </Field>
        <Field id="social-callback-url" label="Callback URL">
          <Input
            id="social-callback-url"
            required
            value={form.callbackUrl}
            onChange={(event) =>
              setForm({ ...form, callbackUrl: event.target.value })
            }
          />
        </Field>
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

      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => !open && setDeleting(null)}
        title="Remove provider"
        description={
          <>
            Remove {deleting?.provider_id}? Accounts that sign in through it
            lose that method.
          </>
        }
        confirmLabel="Remove"
        pending={removeProvider.isPending}
        onConfirm={() => {
          if (deleting) {
            removeProvider.mutate(deleting.id)
          }
        }}
      />
    </div>
  )
}
