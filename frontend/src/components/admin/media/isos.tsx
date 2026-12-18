import type { ColumnDef } from "@tanstack/react-table"
import { useState } from "react"
import {
  createIso,
  deleteIso,
  type IsoView,
  listIsos,
  type MediaGroupView,
} from "@/client"
import { DataGridCard } from "@/components/data-grid"
import type { DataGridFeatures } from "@/components/reui/data-grid/data-grid"
import { DataGridColumnHeader } from "@/components/reui/data-grid/data-grid-column-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Field,
  FormRow,
  Section,
  SelectInput,
  SelectOption,
  useAction,
  useList,
} from "@/features/admin/kit"
import { OsArtwork } from "./os-artwork"

/// Installable ISO images, stacked without a page header.
export function AdminMediaIsosSections({
  groups,
}: {
  groups: MediaGroupView[]
}) {
  const isos = useList(["media", "isos"], async () => {
    const { data } = await listIsos({ throwOnError: true })

    return data?.data ?? []
  })
  const invalidate = [["media", "isos"]]
  const removeIso = useAction(
    (id: string) => deleteIso({ path: { id }, throwOnError: true }),
    invalidate,
  )

  const [isoName, setIsoName] = useState("")
  const [isoDist, setIsoDist] = useState("")
  const [isoArch, setIsoArch] = useState("x86_64")
  const [isoSource, setIsoSource] = useState("")
  const [isoGroup, setIsoGroup] = useState("")

  const createIsoAction = useAction(async () => {
    await createIso({
      body: {
        name: isoName,
        distribution: isoDist,
        architecture: isoArch,
        source: isoSource,
        source_kind: "url",
        media_group: isoGroup === "" ? null : isoGroup,
      },
      throwOnError: true,
    })
  }, invalidate)

  const columns: ColumnDef<DataGridFeatures, IsoView>[] = [
    {
      accessorKey: "name",
      id: "name",
      header: ({ column }) => (
        <DataGridColumnHeader title="Name" column={column} visibility />
      ),
      cell: ({ row }) => (
        <div className="flex items-center gap-2">
          <OsArtwork
            distribution={row.original.distribution}
            mediaGroupArtwork={
              groups.find((group) => group.id === row.original.media_group)
                ?.artwork
            }
          />
          <span className="font-medium">{row.original.name}</span>
        </div>
      ),
      minSize: 180,
      enableSorting: true,
      enableHiding: false,
      enableResizing: true,
    },
    {
      id: "distribution",
      header: ({ column }) => (
        <DataGridColumnHeader title="Distribution" column={column} visibility />
      ),
      cell: ({ row }) => row.original.distribution,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "architecture",
      header: ({ column }) => (
        <DataGridColumnHeader title="Architecture" column={column} visibility />
      ),
      cell: ({ row }) => row.original.architecture,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "media-group",
      header: ({ column }) => (
        <DataGridColumnHeader title="Media group" column={column} visibility />
      ),
      cell: ({ row }) =>
        groups.find((group) => group.id === row.original.media_group)?.name ??
        "—",
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "status",
      header: ({ column }) => (
        <DataGridColumnHeader title="Status" column={column} visibility />
      ),
      cell: ({ row }) => <Badge variant="outline">{row.original.status}</Badge>,
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <Button
          variant="destructive"
          size="sm"
          disabled={removeIso.isPending}
          onClick={() => removeIso.mutate(row.original.id)}
        >
          Delete
        </Button>
      ),
      enableSorting: false,
      enableHiding: true,
      enableResizing: false,
    },
  ]

  return (
    <Section
      title="ISOs"
      description="Installable ISO images available to virtual machines."
      error={isos.error ?? createIsoAction.error ?? removeIso.error}
    >
      <FormRow
        submit="Add ISO"
        pending={createIsoAction.isPending}
        onSubmit={() => createIsoAction.mutate(undefined)}
      >
        <Field
          id="iso-name"
          label="Name"
          value={isoName}
          onChange={setIsoName}
          required
        />
        <Field
          id="iso-distribution"
          label="Distribution"
          value={isoDist}
          onChange={setIsoDist}
          required
        />
        <Field
          id="iso-architecture"
          label="Architecture"
          value={isoArch}
          onChange={setIsoArch}
          required
        />
        <Field
          id="iso-source"
          label="Source"
          value={isoSource}
          onChange={setIsoSource}
          required
        />
        <div className="flex flex-col gap-1.5">
          <SelectInput
            id="iso-media-group"
            value={isoGroup}
            onChange={setIsoGroup}
          >
            <SelectOption value="">No media group</SelectOption>
            {groups.map((group) => (
              <SelectOption key={group.id} value={group.id}>
                {group.name}
              </SelectOption>
            ))}
          </SelectInput>
        </div>
      </FormRow>
      <DataGridCard
        title="ISO library"
        description="ISOs with automatic artwork and media group overrides."
        columns={columns}
        data={isos.data ?? []}
        getRowId={(row) => row.id}
      />
    </Section>
  )
}
