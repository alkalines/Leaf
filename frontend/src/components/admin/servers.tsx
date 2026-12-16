import { useQuery } from "@tanstack/react-query"
import { useState } from "react"
import { adminListServers, type ServerView } from "@/client"
import { Badge, serverStatusTone } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { toApiError } from "@/lib/api"
import { AdminPageHeader, ErrorAlert } from "./common"
import { adminKeys } from "./query-keys"

export function AdminServersScreen() {
  const [ownerInput, setOwnerInput] = useState("")
  const [organizationInput, setOrganizationInput] = useState("")
  const [filters, setFilters] = useState({ ownerId: "", organizationId: "" })

  const servers = useQuery({
    queryKey: adminKeys.servers(filters.ownerId, filters.organizationId),
    queryFn: async () => {
      try {
        const { data } = await adminListServers({
          query: {
            owner_id: filters.ownerId === "" ? undefined : filters.ownerId,
            organization_id:
              filters.organizationId === ""
                ? undefined
                : filters.organizationId,
          },
          throwOnError: true,
        })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const applyFilters = () => {
    setFilters({
      ownerId: ownerInput.trim(),
      organizationId: organizationInput.trim(),
    })
  }

  const clearFilters = () => {
    setOwnerInput("")
    setOrganizationInput("")
    setFilters({ ownerId: "", organizationId: "" })
  }

  return (
    <div className="flex flex-col gap-4">
      <AdminPageHeader
        title="Servers"
        description="Every server in the installation, across owners and organizations."
      />

      <form
        className="flex flex-wrap items-end gap-3 rounded-xl border p-3"
        onSubmit={(event) => {
          event.preventDefault()
          applyFilters()
        }}
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-owner-filter">Owner</Label>
          <Input
            id="server-owner-filter"
            placeholder="Owner id"
            value={ownerInput}
            onChange={(event) => setOwnerInput(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="server-organization-filter">Organization</Label>
          <Input
            id="server-organization-filter"
            placeholder="Organization id"
            value={organizationInput}
            onChange={(event) => setOrganizationInput(event.target.value)}
          />
        </div>
        <Button type="submit">Filter</Button>
        <Button type="button" variant="outline" onClick={clearFilters}>
          Clear
        </Button>
      </form>

      <ErrorAlert error={servers.error} />

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Name</TableHead>
            <TableHead>Owner</TableHead>
            <TableHead>Organization</TableHead>
            <TableHead>Node</TableHead>
            <TableHead>State</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {(servers.data ?? []).map((server: ServerView) => (
            <TableRow key={server.id}>
              <TableCell className="font-medium">{server.name}</TableCell>
              <TableCell>
                <div className="flex flex-col">
                  <span>{server.owner_id}</span>
                  <span className="text-xs text-muted-foreground">
                    {server.owner_type}
                  </span>
                </div>
              </TableCell>
              <TableCell>{server.organization_id ?? "—"}</TableCell>
              <TableCell>{server.node_id}</TableCell>
              <TableCell>
                <Badge variant={serverStatusTone(server.status)}>
                  {server.status}
                </Badge>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
