import { X } from "lucide-react"
import { Fragment } from "react"
import type { NodeView } from "@/client"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

type Region = {
  location: string
  nodes: NodeView[]
}

function groupByRegion(nodes: NodeView[]): Region[] {
  const regions = new Map<string, NodeView[]>()

  for (const node of nodes) {
    const location = node.location.trim() === "" ? "Unassigned" : node.location
    const members = regions.get(location) ?? []
    members.push(node)
    regions.set(location, members)
  }

  return [...regions.entries()]
    .map(([location, members]) => ({
      location,
      nodes: members.sort((left, right) => left.name.localeCompare(right.name)),
    }))
    .sort((left, right) => left.location.localeCompare(right.location))
}

/// Multi-select for a role's node restriction. A region is a node location:
/// picking one adds every node in that location.
export function NodeRestrictionField({
  nodes,
  selected,
  onChange,
  loading = false,
}: {
  nodes: NodeView[]
  selected: string[]
  onChange: (next: string[]) => void
  loading?: boolean
}) {
  const nodeById = new Map(nodes.map((node) => [node.id, node]))
  const regions = groupByRegion(nodes)
  const selectedSet = new Set(selected)

  const toggle = (ids: string[], checked: boolean) => {
    const next = new Set(selected)

    for (const id of ids) {
      if (checked) {
        next.add(id)
      } else {
        next.delete(id)
      }
    }

    onChange([...next])
  }

  return (
    <div className="flex min-h-9 flex-wrap items-center gap-1.5 rounded-md border px-2 py-1.5">
      {selected.length === 0 ? (
        <span className="text-xs text-muted-foreground">Unrestricted</span>
      ) : (
        selected.map((id) => {
          const node = nodeById.get(id)
          const label = node?.name ?? id

          return (
            <span
              key={id}
              className="inline-flex items-center gap-1 rounded-sm border px-1.5 py-0.5 text-xs"
            >
              {label}
              <button
                type="button"
                aria-label={`Remove ${label}`}
                className="text-muted-foreground transition-colors hover:text-foreground"
                onClick={() => onChange(selected.filter((item) => item !== id))}
              >
                <X className="size-3" />
              </button>
            </span>
          )
        })
      )}
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={loading || nodes.length === 0}
          >
            {loading ? "Loading nodes" : "Add node"}
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="start"
          className="max-h-72 w-64 overflow-y-auto"
        >
          {regions.map((region, index) => {
            const ids = region.nodes.map((node) => node.id)
            const count = ids.filter((id) => selectedSet.has(id)).length
            const all = ids.length > 0 && count === ids.length

            return (
              <Fragment key={region.location}>
                {index > 0 ? <DropdownMenuSeparator /> : null}
                <DropdownMenuLabel>{region.location}</DropdownMenuLabel>
                <DropdownMenuCheckboxItem
                  checked={all ? true : count > 0 ? "indeterminate" : false}
                  onCheckedChange={(checked) => toggle(ids, checked === true)}
                  onSelect={(event) => event.preventDefault()}
                >
                  Region · {region.location}
                </DropdownMenuCheckboxItem>
                {region.nodes.map((node) => (
                  <DropdownMenuCheckboxItem
                    key={node.id}
                    checked={selectedSet.has(node.id)}
                    onCheckedChange={(checked) =>
                      toggle([node.id], checked === true)
                    }
                    onSelect={(event) => event.preventDefault()}
                    className="pl-6"
                  >
                    {node.name}
                  </DropdownMenuCheckboxItem>
                ))}
              </Fragment>
            )
          })}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}
