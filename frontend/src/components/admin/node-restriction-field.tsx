import type { NodeView } from "@/client"
import {
  MultiValueInput,
  type MultiValueOption,
} from "@/components/interface/multi-value-input"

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

/// Multi-select for regions and nodes. A region is a node location: picking
/// one adds every node in that location.
export function NodeRestrictionField({
  id,
  label,
  nodes,
  selected,
  onChange,
  loading = false,
  allowCustom = false,
  required = false,
}: {
  id: string
  label: string
  nodes: NodeView[]
  selected: string[]
  onChange: (next: string[]) => void
  loading?: boolean
  allowCustom?: boolean
  required?: boolean
}) {
  const regions = groupByRegion(nodes)
  const options: MultiValueOption[] = [
    ...regions.map((region) => ({
      value: `region:${region.location}`,
      label: `${region.location} (${region.nodes.length} ${region.nodes.length === 1 ? "node" : "nodes"})`,
      values: region.nodes.map((node) => node.id),
    })),
    ...nodes
      .slice()
      .sort((left, right) => left.name.localeCompare(right.name))
      .map((node) => ({ value: node.id, label: node.name })),
  ]

  return (
    <MultiValueInput
      id={id}
      label={label}
      value={selected}
      onChange={onChange}
      options={options}
      allowCustom={allowCustom}
      disabled={loading}
      required={required}
      placeholder={loading ? "Loading nodes…" : "Add region or node…"}
      emptyText="No regions or nodes found."
    />
  )
}
