import { createFileRoute } from "@tanstack/react-router"
import { Auth } from "@/components/auth/auth"
import { validateAuthSearch } from "@/components/auth/auth-layout"

export const Route = createFileRoute("/auth/reset-password")({
  validateSearch: (search) => validateAuthSearch(search),
  component: () => {
    const search = Route.useSearch()
    return <Auth view="reset-password" {...search} />
  },
})
