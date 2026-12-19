import { createFileRoute } from "@tanstack/react-router"
import { InstallerWizard } from "@/components/installer/installer-wizard"

export const Route = createFileRoute("/installer")({
  component: InstallerWizard,
})
