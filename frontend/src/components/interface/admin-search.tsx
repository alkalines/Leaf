import { useNavigate } from "@tanstack/react-router"
import { Search } from "lucide-react"
import { useEffect, useState } from "react"
import { type SearchHitView, searchPanel } from "@/client"
import { Badge } from "@/components/ui/badge"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/components/ui/input-group"
import { useQueryData } from "@/features/admin/kit"

const SEARCH_DELAY_MS = 250

const KIND_LABELS: Record<string, string> = {
  server: "Server",
  node: "Node",
  user: "User",
  template: "Template",
  iso: "ISO",
  ip: "IP address",
  "ip-pool": "IP pool",
}

/// The administration-wide search field: one text box that queries the
/// universal search endpoint and opens the matching administration screen.
export function AdminSearch() {
  const navigate = useNavigate()
  const [term, setTerm] = useState("")
  const [queryTerm, setQueryTerm] = useState("")

  useEffect(() => {
    const trimmed = term.trim()
    if (trimmed === "") {
      setQueryTerm("")
      return
    }

    const timer = window.setTimeout(
      () => setQueryTerm(trimmed),
      SEARCH_DELAY_MS,
    )
    return () => window.clearTimeout(timer)
  }, [term])

  const results = useQueryData(
    ["admin", "search", queryTerm],
    async () => {
      const { data } = await searchPanel({
        query: { q: queryTerm, per_page: 10 },
        throwOnError: true,
      })

      return data?.data ?? []
    },
    { enabled: queryTerm !== "" },
  )

  function close() {
    setTerm("")
    setQueryTerm("")
  }

  function openHit(hit: SearchHitView) {
    switch (hit.kind) {
      case "server":
        void navigate({
          to: "/servers/$serverId",
          params: { serverId: hit.id },
        })
        break
      case "node":
        void navigate({
          to: "/admin/nodes/$nodeId",
          params: { nodeId: hit.id },
        })
        break
      case "user":
        void navigate({ to: "/admin/users" })
        break
      case "template":
      case "iso":
        void navigate({ to: "/admin/servers/operating-systems" })
        break
      case "ip":
      case "ip-pool":
        void navigate({ to: "/admin/network" })
        break
      default:
        void navigate({ to: "/admin" })
    }
    close()
  }

  const showResults = term.trim() !== "" && queryTerm !== ""

  return (
    <div className="relative">
      <InputGroup>
        <InputGroupAddon>
          <Search className="size-4" />
        </InputGroupAddon>
        <InputGroupInput
          type="search"
          value={term}
          placeholder="Search administration"
          aria-label="Search administration"
          onChange={(event) => setTerm(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              close()
            }
          }}
        />
      </InputGroup>

      {showResults ? (
        <div className="absolute top-full right-0 left-0 z-40 mt-1 rounded-md border bg-popover p-1">
          {results.isPending ? (
            <p className="px-2 py-1.5 text-sm text-muted-foreground">
              Searching…
            </p>
          ) : results.data && results.data.length > 0 ? (
            <ul className="flex flex-col">
              {results.data.map((hit) => (
                <li key={`${hit.kind}-${hit.id}`}>
                  <button
                    type="button"
                    className="flex w-full items-center justify-between gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-muted"
                    onClick={() => openHit(hit)}
                  >
                    <span className="truncate">{hit.label}</span>
                    <Badge variant="outline">
                      {KIND_LABELS[hit.kind] ?? hit.kind}
                    </Badge>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="px-2 py-1.5 text-sm text-muted-foreground">
              No matches.
            </p>
          )}
        </div>
      ) : null}
    </div>
  )
}
