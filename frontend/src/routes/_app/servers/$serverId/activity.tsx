import { createFileRoute } from "@tanstack/react-router"
import { AuditLogView } from "@/features/audit/audit-log"

export const Route = createFileRoute("/_app/servers/$serverId/activity")({
  component: ServerActivityRoute,
})

function ServerActivityRoute() {
  const { serverId } = Route.useParams()

  return (
    <AuditLogView
      scope={{ kind: "server", serverId }}
      title="Activity Log"
      description="Audit entries recorded for this server."
      emptyTitle="No activity yet"
      emptyDescription="Actions on this server will appear here."
    />
  )
}
