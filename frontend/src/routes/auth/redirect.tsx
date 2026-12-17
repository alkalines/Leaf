import { createFileRoute } from "@tanstack/react-router"
import { Auth } from "@/components/auth/auth"
import { validateAuthSearch } from "@/components/auth/auth-layout"

export const Route = createFileRoute("/auth/redirect")({
  validateSearch: (search) => validateAuthSearch(search),
  component: () => {
    const search = Route.useSearch()
    return <Auth view="redirect" {...search} />
  },
})
