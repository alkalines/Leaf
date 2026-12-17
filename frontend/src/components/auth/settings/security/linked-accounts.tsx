import { cn } from "cn"
import { Link2, Unlink } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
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
import { errorMessage } from "@/features/sessions/hooks"
import {
  useLinkedIdentities,
  useLinkIdentity,
  useUnlinkIdentity,
} from "@/features/settings/hooks"

export type LinkedAccountsProps = {
  className?: string
}

/// Linked external identities and a form to link another one.
export function LinkedAccounts({ className }: LinkedAccountsProps) {
  const identities = useLinkedIdentities()
  const link = useLinkIdentity()
  const unlink = useUnlinkIdentity()
  const [providerId, setProviderId] = useState("")
  const [subject, setSubject] = useState("")
  const [email, setEmail] = useState("")

  const list = identities.data ?? []

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      await link.mutateAsync({
        provider_id: providerId.trim(),
        subject: subject.trim(),
        ...(email.trim() ? { email: email.trim() } : {}),
      })
      setProviderId("")
      setSubject("")
      setEmail("")
      toast.success("Identity linked.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function remove(target: string) {
    try {
      await unlink.mutateAsync(target)
      toast.success("Identity unlinked.")
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">Linked accounts</h2>
      <Card className={cn(className)}>
        <CardContent className="flex flex-col gap-4">
          {list.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              No linked identities.
            </p>
          ) : (
            <div className="flex flex-col gap-2">
              {list.map((identity) => (
                <Item key={`${identity.provider_id}-${identity.subject}`}>
                  <ItemMedia variant="icon">
                    <Link2 />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>{identity.provider_id}</ItemTitle>
                    <ItemDescription>
                      {identity.email || identity.subject}
                    </ItemDescription>
                  </ItemContent>
                  <ItemActions>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={unlink.isPending}
                      onClick={() => void remove(identity.subject)}
                    >
                      <Unlink className="size-4" />
                      Unlink
                    </Button>
                  </ItemActions>
                </Item>
              ))}
            </div>
          )}

          <form onSubmit={submit} className="flex flex-col gap-3 border-t pt-4">
            <Field>
              <FieldLabel htmlFor="link-provider">Provider</FieldLabel>
              <Input
                id="link-provider"
                value={providerId}
                onChange={(event) => setProviderId(event.target.value)}
                placeholder="oidc"
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="link-subject">Subject</FieldLabel>
              <Input
                id="link-subject"
                value={subject}
                onChange={(event) => setSubject(event.target.value)}
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="link-email">Email (optional)</FieldLabel>
              <Input
                id="link-email"
                type="email"
                value={email}
                onChange={(event) => setEmail(event.target.value)}
              />
            </Field>
            <Button type="submit" size="sm" disabled={link.isPending}>
              Link identity
            </Button>
          </form>
        </CardContent>
      </Card>
    </div>
  )
}
