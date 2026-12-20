import { Plus, Trash2 } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { StatusBadge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardFooter } from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item"
import { Skeleton } from "@/components/ui/skeleton"
import { useSession } from "@/features/sessions/hooks"
import {
  useCreateSsoProvider,
  useDeleteSsoProvider,
  useSsoProviders,
} from "@/features/settings/hooks"
import { errorMessage } from "@/lib/api"

export type OrganizationSsoProvidersProps = {
  className?: string
  organizationId: string
  organizationSlug: string
}

/// Organization-scoped SSO provider configurations.
export function OrganizationSsoProviders({
  className,
  organizationId,
}: OrganizationSsoProvidersProps) {
  const providers = useSsoProviders()
  const create = useCreateSsoProvider()
  const remove = useDeleteSsoProvider()
  const account = useSession().data
  const permissions = account?.permissions ?? []
  const rootAdmin = permissions.includes("root admin")
  const canCreate = rootAdmin || permissions.includes("sso create")
  const canDelete = rootAdmin || permissions.includes("sso delete")
  const [providerId, setProviderId] = useState("")
  const [issuer, setIssuer] = useState("")
  const [clientId, setClientId] = useState("")
  const [clientSecret, setClientSecret] = useState("")
  const [callbackUrl, setCallbackUrl] = useState("")

  const list = (providers.data ?? []).filter(
    (provider) => provider.organization_id === organizationId,
  )

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await create.mutateAsync({
        kind: "organization",
        provider_id: providerId.trim(),
        issuer: issuer.trim() || null,
        client_id: clientId.trim(),
        client_secret: clientSecret,
        callback_url: callbackUrl.trim(),
        organization_id: organizationId,
        scopes: ["openid", "email", "profile"],
        enabled: true,
      })
      setProviderId("")
      setIssuer("")
      setClientId("")
      setClientSecret("")
      setCallbackUrl("")
      toast.success("SSO provider created.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function removeOne(id: string) {
    try {
      await remove.mutateAsync(id)
      toast.success("SSO provider removed.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div className={className}>
      <h2 className="mb-1 text-sm font-semibold">Organization SSO</h2>
      <p className="mb-3 text-sm text-muted-foreground">
        Members sign in by entering their email; the panel redirects them to
        this organization's identity provider when SSO is configured.
      </p>
      <Card className="p-0">
        <CardContent className="p-0">
          {providers.isPending ? (
            <div className="p-4">
              <Skeleton className="h-10 w-full" />
            </div>
          ) : providers.isError ? (
            <p role="alert" className="p-4 text-sm text-destructive">
              {errorMessage(providers.error)}
            </p>
          ) : list.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              No SSO providers configured for this organization.
            </p>
          ) : (
            <div className="divide-y">
              {list.map((provider) => (
                <Item key={provider.id} className="border-0">
                  <ItemMedia variant="icon">
                    <Plus />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      {provider.provider_id}
                      <StatusBadge
                        tone={provider.enabled ? "default" : "secondary"}
                      >
                        {provider.enabled ? "Enabled" : "Disabled"}
                      </StatusBadge>
                    </ItemTitle>
                    <ItemDescription>
                      {provider.issuer || provider.client_id}
                    </ItemDescription>
                  </ItemContent>
                  <ItemActions>
                    {canDelete ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Remove ${provider.provider_id}`}
                        disabled={remove.isPending}
                        onClick={() => void removeOne(provider.id)}
                      >
                        <Trash2 className="size-4" />
                      </Button>
                    ) : null}
                  </ItemActions>
                </Item>
              ))}
            </div>
          )}
        </CardContent>
        {canCreate ? (
          <CardFooter>
            <form
              onSubmit={submit}
              className="flex w-full flex-col gap-3 md:flex-row md:flex-wrap md:items-end"
            >
              <Field className="min-w-40 flex-1">
                <FieldLabel htmlFor="sso-provider-id">Provider id</FieldLabel>
                <Input
                  id="sso-provider-id"
                  value={providerId}
                  onChange={(event) => setProviderId(event.target.value)}
                  required
                />
              </Field>
              <Field className="min-w-40 flex-1">
                <FieldLabel htmlFor="sso-issuer">Issuer</FieldLabel>
                <Input
                  id="sso-issuer"
                  required
                  placeholder="https://idp.example.com"
                  value={issuer}
                  onChange={(event) => setIssuer(event.target.value)}
                />
              </Field>
              <Field className="min-w-40 flex-1">
                <FieldLabel htmlFor="sso-client-id">Client id</FieldLabel>
                <Input
                  id="sso-client-id"
                  value={clientId}
                  onChange={(event) => setClientId(event.target.value)}
                  required
                />
              </Field>
              <Field className="min-w-40 flex-1">
                <FieldLabel htmlFor="sso-client-secret">
                  Client secret
                </FieldLabel>
                <Input
                  id="sso-client-secret"
                  type="password"
                  value={clientSecret}
                  onChange={(event) => setClientSecret(event.target.value)}
                  required
                />
              </Field>
              <Field className="min-w-40 flex-1">
                <FieldLabel htmlFor="sso-callback">Callback URL</FieldLabel>
                <Input
                  id="sso-callback"
                  value={callbackUrl}
                  onChange={(event) => setCallbackUrl(event.target.value)}
                  required
                />
              </Field>
              <Button type="submit" size="sm" disabled={create.isPending}>
                Add provider
              </Button>
            </form>
          </CardFooter>
        ) : null}
      </Card>
    </div>
  )
}
