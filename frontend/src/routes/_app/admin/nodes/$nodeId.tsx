import { createFileRoute } from "@tanstack/react-router"
import { requireAdminPermission } from "@/components/admin/guard"
import { NodeDetailScreen } from "@/components/admin/node-detail"

export const Route = createFileRoute("/_app/admin/nodes/$nodeId")({
  beforeLoad: async ({ context }) => {
    await requireAdminPermission(context.queryClient, ["node view"])
  },
  component: NodeDetail,
})

function NodeDetail() {
  const { nodeId } = Route.useParams()

  return <NodeDetailScreen nodeId={nodeId} />
}
