import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { cn } from "cn"
import { Eye, EyeOff, RefreshCw } from "lucide-react"
import { useState } from "react"
import {
  generateSftpCredentials,
  listServerAddresses,
  type SftpCredentialView,
} from "@/client"
import { client } from "@/client/client.gen"
import { ErrorAlert } from "@/components/admin/common"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { toApiError } from "@/lib/api"

async function fetchSftpCredentials(
  serverId: string,
): Promise<SftpCredentialView | null> {
  try {
    const { data } = await client.get<
      { 200: SftpCredentialView | null },
      unknown,
      true
    >({
      url: `/api/v1/servers/${serverId}/sftp/credentials`,
      throwOnError: true,
    })

    return data ?? null
  } catch (error) {
    throw toApiError(error)
  }
}

function CredentialBox({
  label,
  value,
  testId,
  blurred,
}: {
  label: string
  value: string
  testId: string
  blurred: boolean
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1 rounded-md border bg-background p-3">
      <span className="text-xs text-muted-foreground">{label}</span>
      <span
        data-testid={testId}
        className={cn(
          "font-mono text-sm break-all",
          blurred && "blur-sm select-none",
        )}
      >
        {value}
      </span>
    </div>
  )
}

/// The server's SFTP credentials: blurred until generated, masked until
/// revealed, with generate/regenerate and browser SFTP connection actions.
export function SftpCredentialsCard({ serverId }: { serverId: string }) {
  const queryClient = useQueryClient()
  const [revealed, setRevealed] = useState(false)

  const credentialsQuery = useQuery({
    queryKey: ["server", serverId, "sftp-credentials"],
    queryFn: () => fetchSftpCredentials(serverId),
  })
  const addressesQuery = useQuery({
    queryKey: ["server", serverId, "addresses"],
    queryFn: async () => {
      try {
        const { data } = await listServerAddresses({
          path: { id: serverId },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const generate = useMutation({
    mutationFn: async () => {
      const { data } = await generateSftpCredentials({
        path: { id: serverId },
        throwOnError: true,
      })

      return data
    },
    onSuccess: (data) => {
      if (data) {
        queryClient.setQueryData(["server", serverId, "sftp-credentials"], data)
      }
      setRevealed(false)
    },
  })

  const credentials = credentialsQuery.data ?? null
  const hasCredentials = credentials !== null
  const addresses = addressesQuery.data ?? []
  const ip =
    addresses.find((address) => address.primary && !address.ipv6)?.address ??
    addresses.find((address) => !address.ipv6)?.address ??
    addresses[0]?.address ??
    ""
  const ipDisplay = ip === "" ? "Unavailable" : ip
  const sftpUrl =
    credentials !== null && ip !== ""
      ? `sftp://${encodeURIComponent(credentials.username)}@${ip}`
      : null
  const urlDisplay =
    credentials === null
      ? `sftp://sftp-username@${ipDisplay}`
      : `sftp://${revealed ? credentials.username : "••••••••"}@${ipDisplay}`
  const blurClass = !hasCredentials && "blur-sm select-none"

  return (
    <Card>
      <CardHeader>
        <CardTitle>
          <h2>SFTP Credentials</h2>
        </CardTitle>
        <CardDescription>Connect to this server over SFTP.</CardDescription>
        <CardAction>
          <ButtonGroup>
            <Button
              variant="outline"
              size="sm"
              disabled={generate.isPending}
              onClick={() => generate.mutate()}
            >
              <RefreshCw className="size-4" />
              {hasCredentials ? "Regenerate" : "Generate"}
            </Button>
            {hasCredentials ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                aria-label={
                  revealed
                    ? "Hide username and password"
                    : "Show username and password"
                }
                onClick={() => setRevealed(!revealed)}
              >
                {revealed ? (
                  <EyeOff className="size-4" />
                ) : (
                  <Eye className="size-4" />
                )}
                {revealed ? "Hide" : "Show"}
              </Button>
            ) : null}
          </ButtonGroup>
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        <ErrorAlert
          error={
            generate.error ?? credentialsQuery.error ?? addressesQuery.error
          }
        />
        <div className="grid gap-3 sm:grid-cols-3">
          <CredentialBox
            label="IP"
            testId="sftp-ip"
            value={ipDisplay}
            blurred={!hasCredentials}
          />
          <CredentialBox
            label="Username"
            testId="sftp-username"
            value={
              credentials === null
                ? "sftp-username"
                : revealed
                  ? credentials.username
                  : "••••••••"
            }
            blurred={!hasCredentials}
          />
          <CredentialBox
            label="Password"
            testId="sftp-password"
            value={
              credentials === null
                ? "••••••••"
                : revealed
                  ? credentials.password
                  : "••••••••"
            }
            blurred={!hasCredentials}
          />
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border bg-background p-3">
          <div className="flex min-w-0 flex-col gap-1">
            <span className="text-xs text-muted-foreground">URL</span>
            <span
              data-testid="sftp-url"
              className={cn("font-mono text-sm break-all", blurClass)}
            >
              {urlDisplay}
            </span>
          </div>
          {sftpUrl !== null ? (
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                window.location.href = sftpUrl
              }}
            >
              Connect to SFTP
            </Button>
          ) : null}
        </div>
      </CardContent>
    </Card>
  )
}
