import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { cn } from "cn"
import { type LucideIcon, OctagonX, Pause, Play, RotateCw } from "lucide-react"
import { useEffect, useRef } from "react"
import { toast } from "sonner"
import {
  listPowerActions,
  type PowerActionView,
  requestPower,
  type ServerView,
} from "@/client"
import { Button } from "@/components/ui/button"
import { ButtonGroup } from "@/components/ui/button-group"
import { errorMessage } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"

type PowerAction = "start" | "stop" | "restart" | "kill"

const POWER_ACTIONS: readonly PowerAction[] = [
  "start",
  "stop",
  "restart",
  "kill",
]

function isPowerAction(value: string): value is PowerAction {
  return (POWER_ACTIONS as readonly string[]).includes(value)
}

type PowerControl = {
  action: PowerAction
  label: string
  icon: LucideIcon
  variant: "default" | "outline" | "destructive"
  disabled: boolean
}

/// The controls the server's state allows. A stop action the node has not
/// finished yet turns the primary control into Kill so the user can force the
/// shutdown; every other pending action disables the group until it settles.
function powerControls(
  server: Pick<ServerView, "status" | "suspended">,
  pendingAction: PowerAction | null,
  requesting: boolean,
): PowerControl[] {
  if (server.suspended) {
    return []
  }

  if (server.status === "stopped") {
    return [
      {
        action: "start",
        label: "Start",
        icon: Play,
        variant: "outline",
        disabled: requesting || pendingAction !== null,
      },
    ]
  }

  if (server.status === "running") {
    if (pendingAction === "stop") {
      return [
        {
          action: "kill",
          label: "Kill",
          icon: OctagonX,
          variant: "destructive",
          disabled: requesting,
        },
      ]
    }

    if (pendingAction === "kill") {
      return [
        {
          action: "kill",
          label: "Kill",
          icon: OctagonX,
          variant: "destructive",
          disabled: true,
        },
      ]
    }

    const busy = requesting || pendingAction !== null

    return [
      {
        action: "stop",
        label: "Stop",
        icon: Pause,
        variant: "outline",
        disabled: busy,
      },
      {
        action: "restart",
        label: "Restart",
        icon: RotateCw,
        variant: "outline",
        disabled: busy,
      },
    ]
  }

  return []
}

/// The latest power action and the request mutation for one server. While an
/// action is requested, the history is polled until the worker settles it, then
/// the server query refreshes so the state and buttons follow the API.
function usePowerActions(serverId: string) {
  const queryClient = useQueryClient()
  const history = useQuery({
    queryKey: keys.powerActions(serverId),
    queryFn: async () => {
      try {
        const { data } = await listPowerActions({
          path: { id: serverId },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
    refetchInterval: (query) => {
      const latest = query.state.data?.at(-1)

      return latest?.status === "requested" ? 1_000 : false
    },
  })

  const latest = history.data?.at(-1)
  const pending =
    latest?.status === "requested" && isPowerAction(latest.action)
      ? latest.action
      : null

  const wasPending = useRef(false)
  useEffect(() => {
    if (wasPending.current && pending === null) {
      void queryClient.invalidateQueries({
        queryKey: keys.server(serverId),
        exact: true,
      })
    }
    wasPending.current = pending !== null
  }, [pending, queryClient, serverId])

  const power = useMutation({
    mutationFn: async (action: PowerAction) => {
      try {
        const { data } = await requestPower({
          path: { id: serverId },
          body: { action },
          throwOnError: true,
        })

        return data
      } catch (error) {
        throw toApiError(error)
      }
    },
    onSuccess: (record: PowerActionView) => {
      queryClient.setQueryData<PowerActionView[]>(
        keys.powerActions(serverId),
        (current) => [...(current ?? []), record],
      )
      void queryClient.invalidateQueries({
        queryKey: keys.powerActions(serverId),
      })
      if (record.status !== "requested") {
        void queryClient.invalidateQueries({
          queryKey: keys.server(serverId),
          exact: true,
        })
      }
    },
    onError: (error) => {
      toast.error(errorMessage(error))
    },
  })

  return { pending, power }
}

/// The dynamic power button group shared by the Console header and the server
/// sidebar.
export function ServerPowerActions({
  server,
  className,
}: {
  server: Pick<ServerView, "id" | "status" | "suspended">
  className?: string
}) {
  const { pending, power } = usePowerActions(server.id)
  const controls = powerControls(server, pending, power.isPending)

  if (controls.length === 0) {
    return null
  }

  return (
    <ButtonGroup
      aria-label="Power actions"
      className={cn("grid", className)}
      style={{
        gridTemplateColumns: `repeat(${controls.length}, minmax(0, 1fr))`,
      }}
    >
      {controls.map((control) => {
        const Icon = control.icon

        return (
          <Button
            key={control.action}
            size="sm"
            variant={control.variant}
            disabled={control.disabled}
            onClick={() => power.mutate(control.action)}
          >
            <Icon />
            {control.label}
          </Button>
        )
      })}
    </ButtonGroup>
  )
}
