import { createFileRoute } from "@tanstack/react-router"

export const Route = createFileRoute("/")({
  component: () => (
    <main className="flex h-screen items-center justify-center">
      <h1 className="text-2xl font-semibold">Leaf</h1>
    </main>
  ),
})
