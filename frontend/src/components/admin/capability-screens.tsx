import { type AdminCapability, isCapabilityAvailable } from "./capabilities"
import { AdminPageHeader } from "./common"

/// A placeholder admin screen for a capability whose backend endpoints arrive
/// in a later change. While the capability is unavailable the component
/// renders nothing; the route guard also redirects away, so no control backed
/// by a missing endpoint can ever appear.
export function AdminCapabilityScreen({
  capability,
  title,
  description,
}: {
  capability: AdminCapability
  title: string
  description: string
}) {
  if (!isCapabilityAvailable(capability)) {
    return null
  }

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader title={title} description={description} />
      <p className="text-sm text-muted-foreground">
        This capability is available, but its screen has no controls yet.
      </p>
    </div>
  )
}
