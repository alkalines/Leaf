import { cn } from "cn"
import { KeyRound, Trash2 } from "lucide-react"
import { useState } from "react"
import { toast } from "sonner"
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
import { errorMessage } from "@/features/sessions/hooks"
import { usePasskeys, useRemovePasskey } from "@/features/settings/hooks"
import { useTranslation } from "@/lib/i18n"
import { registerPasskey } from "@/lib/passkeys"

export type PasskeysProps = {
  className?: string
}

/// Registered passkeys with registration and removal controls.
export function Passkeys({ className }: PasskeysProps) {
  const { t } = useTranslation()
  const passkeys = usePasskeys()
  const remove = useRemovePasskey()
  const [name, setName] = useState("")
  const [registering, setRegistering] = useState(false)

  const list = passkeys.data ?? []

  async function submit(event: { preventDefault: () => void }) {
    event.preventDefault()
    setRegistering(true)
    try {
      await registerPasskey(name.trim())
      setName("")
      toast.success(t("auth.security.passkeyRegistered"))
    } catch (error) {
      toast.error(error instanceof Error ? error.message : errorMessage(error))
    } finally {
      setRegistering(false)
    }
  }

  async function removeOne(id: string) {
    try {
      await remove.mutateAsync(id)
      toast.success(t("auth.security.passkeyRemoved"))
    } catch (error) {
      toast.error(errorMessage(error))
    }
  }

  return (
    <div>
      <h2 className="mb-3 text-sm font-semibold">
        {t("auth.security.passkeys")}
      </h2>
      <Card className={cn(className)}>
        <CardContent className="flex flex-col gap-4">
          {list.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              {t("auth.security.noPasskeys")}
            </p>
          ) : (
            <div className="flex flex-col gap-2">
              {list.map((passkey) => (
                <Item key={passkey.id}>
                  <ItemMedia variant="icon">
                    <KeyRound />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>{passkey.name}</ItemTitle>
                    <ItemDescription>{passkey.created_at}</ItemDescription>
                  </ItemContent>
                  <ItemActions>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={remove.isPending}
                      onClick={() => void removeOne(passkey.id)}
                    >
                      <Trash2 className="size-4" />
                      {t("common.remove")}
                    </Button>
                  </ItemActions>
                </Item>
              ))}
            </div>
          )}
        </CardContent>
        <CardFooter>
          <form
            onSubmit={submit}
            className="flex w-full flex-wrap items-end gap-2"
          >
            <Field className="min-w-48 flex-1">
              <FieldLabel htmlFor="passkey-name">
                {t("auth.security.passkeyName")}
              </FieldLabel>
              <Input
                id="passkey-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                placeholder={t("auth.security.passkeyPlaceholder")}
                disabled={registering}
                required
              />
            </Field>
            <Button type="submit" size="sm" disabled={registering}>
              {t("auth.security.addPasskey")}
            </Button>
          </form>
        </CardFooter>
      </Card>
    </div>
  )
}
