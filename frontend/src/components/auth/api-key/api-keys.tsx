import { Construction } from "lucide-react"
import { EmptyState } from "@/components/interface/primitives"
import { Card, CardContent } from "@/components/ui/card"

export type ApiKeysProps = {
  className?: string
}

/// Personal or organization API keys stay inert until the API access system
/// lands in the `add-api-access` change.
export function ApiKeys({ className }: ApiKeysProps) {
  return (
    <div className={className}>
      <div className="mb-3 flex items-end justify-between gap-3">
        <h2 className="truncate text-sm font-semibold">API keys</h2>
      </div>
      <Card className="p-0">
        <CardContent className="p-0">
          <EmptyState
            className="border-0"
            icon={Construction}
            title="To be constructed"
            description="API key management is being built."
          />
        </CardContent>
      </Card>
    </div>
  )
}
