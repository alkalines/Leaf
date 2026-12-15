import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@/components/ui/button"

export const Route = createFileRoute("/")({
  component: () => (
    <main className="flex h-screen flex-col items-center justify-center gap-4">
      <h1 className="text-2xl font-semibold">Leaf</h1>
      <Button variant="outline">Painel de hospedagem</Button>
    </main>
  ),
})
