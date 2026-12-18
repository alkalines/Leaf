import { Key, Plus, Trash2 } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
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
import { errorMessage } from "@/features/sessions/hooks"
import {
  useApiKeys,
  useCreateApiKey,
  useRevokeApiKey,
} from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"

export type ApiKeysProps = {
  className?: string
  organizationId?: string
  hideCreate?: boolean
  hideDelete?: boolean
}

/// Personal or organization API keys with create and revoke controls.
export function ApiKeys({
  className,
  organizationId,
  hideCreate,
  hideDelete,
}: ApiKeysProps) {
  const { t } = useTranslation()
  const keys = useApiKeys(organizationId)
  const create = useCreateApiKey(organizationId)
  const revoke = useRevokeApiKey(organizationId)
  const [createOpen, setCreateOpen] = useState(false)
  const [name, setName] = useState("")
  const [scope, setScope] = useState("")
  const [secret, setSecret] = useState<string | null>(null)

  const list = keys.data ?? []
  const [copied, setCopied] = useState(false)

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    try {
      const created = await create.mutateAsync({
        name: name.trim(),
        scope: scope
          .split(",")
          .map((value) => value.trim())
          .filter(Boolean),
        allowed_ips: [],
      })
      setSecret(created.secret)
      setName("")
      setScope("")
      setCopied(false)
      toast.success(t("auth.apiKeys.created"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  async function copySecret() {
    if (!secret) return
    try {
      await navigator.clipboard.writeText(secret)
      setCopied(true)
    } catch {
      toast.error(t("auth.apiKeys.copyError"))
    }
  }

  async function revokeOne(id: string) {
    try {
      await revoke.mutateAsync(id)
      toast.success(t("auth.apiKeys.revoked"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  function closeCreate(next: boolean) {
    setCreateOpen(next)
    if (!next) {
      setSecret(null)
      setName("")
      setScope("")
      setCopied(false)
    }
  }

  return (
    <div className={className}>
      <div className="mb-3 flex items-end justify-between gap-3">
        <h2 className="truncate text-sm font-semibold">
          {t("auth.apiKeys.title")}
        </h2>
        {!hideCreate && (
          <Button size="sm" onClick={() => setCreateOpen(true)}>
            <Plus className="size-4" />
            {t("auth.apiKeys.create")}
          </Button>
        )}
      </div>
      <Card className="p-0">
        <CardContent className="p-0">
          {keys.isPending ? (
            <div className="p-4">
              <Skeleton className="h-10 w-full" />
            </div>
          ) : keys.isError ? (
            <p role="alert" className="p-4 text-sm text-destructive">
              {errorMessage(keys.error)}
            </p>
          ) : list.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t("auth.apiKeys.empty")}
            </p>
          ) : (
            <div className="divide-y">
              {list.map((key) => (
                <Item key={key.id} className="border-0">
                  <ItemMedia variant="icon">
                    <Key />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      {key.name}
                      <Badge variant="outline">{key.prefix}…</Badge>
                    </ItemTitle>
                    <ItemDescription>
                      {key.scope.length > 0
                        ? key.scope.join(", ")
                        : t("auth.apiKeys.noScope")}
                      {key.expires_at
                        ? t("auth.apiKeys.expires", { time: key.expires_at })
                        : ""}
                      {key.last_used_at
                        ? t("auth.apiKeys.lastUsed", { time: key.last_used_at })
                        : t("auth.apiKeys.neverUsed")}
                      {key.revoked_at ? t("auth.apiKeys.revokedTag") : ""}
                    </ItemDescription>
                  </ItemContent>
                  {!hideDelete && !key.revoked_at && (
                    <ItemActions>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={t("auth.apiKeys.revoke", {
                          name: key.name,
                        })}
                        disabled={revoke.isPending}
                        onClick={() => void revokeOne(key.id)}
                      >
                        <Trash2 className="size-4" />
                      </Button>
                    </ItemActions>
                  )}
                </Item>
              ))}
            </div>
          )}
        </CardContent>
      </Card>

      <Dialog open={createOpen} onOpenChange={closeCreate}>
        <DialogContent>
          {secret ? (
            <div className="flex flex-col gap-4">
              <DialogHeader>
                <DialogTitle>{t("auth.apiKeys.secretTitle")}</DialogTitle>
                <DialogDescription>
                  {t("auth.apiKeys.secretDesc")}
                </DialogDescription>
              </DialogHeader>
              <div className="flex gap-2">
                <Input
                  readOnly
                  value={secret}
                  aria-label={t("auth.apiKeys.secretLabel")}
                />
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => void copySecret()}
                >
                  {copied ? t("auth.apiKeys.copied") : t("common.copy")}
                </Button>
              </div>
              <DialogFooter>
                <Button type="button" onClick={() => closeCreate(false)}>
                  {t("common.done")}
                </Button>
              </DialogFooter>
            </div>
          ) : (
            <form onSubmit={submit} className="flex flex-col gap-4">
              <DialogHeader>
                <DialogTitle>{t("auth.apiKeys.create")}</DialogTitle>
                <DialogDescription>
                  {t("auth.apiKeys.createDesc")}
                </DialogDescription>
              </DialogHeader>
              <Field>
                <FieldLabel htmlFor="api-key-name">
                  {t("common.name")}
                </FieldLabel>
                <Input
                  id="api-key-name"
                  value={name}
                  disabled={create.isPending}
                  onChange={(event) => setName(event.target.value)}
                  required
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="api-key-scope">
                  {t("auth.apiKeys.permissions")}
                </FieldLabel>
                <Input
                  id="api-key-scope"
                  value={scope}
                  disabled={create.isPending}
                  onChange={(event) => setScope(event.target.value)}
                  placeholder="server list, server power"
                />
              </Field>
              <DialogFooter>
                <DialogClose asChild>
                  <Button type="button" variant="outline">
                    {t("common.cancel")}
                  </Button>
                </DialogClose>
                <Button type="submit" disabled={create.isPending}>
                  {t("auth.apiKeys.create")}
                </Button>
              </DialogFooter>
            </form>
          )}
        </DialogContent>
      </Dialog>
    </div>
  )
}
