import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { render, screen } from "@testing-library/react"
import { beforeEach, describe, expect, it } from "vitest"
import { LanguageProvider } from "@/lib/i18n"
import { installPanel, json, type Panel } from "@/test/panel"
import { StatsChart } from "./stats-chart"

let panel: Panel

beforeEach(() => {
  panel = installPanel()
  panel.on("GET /api/v1/users/me", () =>
    json({
      id: "6a1c1f1e-0000-4000-8000-000000000001",
      email: "owner@example.com",
      is_admin: false,
      two_factor_active: false,
    }),
  )
})

describe("the stats chart", () => {
  it("draws cpu, memory, and network readings", async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: 0 } },
    })

    render(
      <QueryClientProvider client={queryClient}>
        <LanguageProvider>
          <StatsChart readings={[{ cpu: 0.5, memory: 256, rx: 10, tx: 5 }]} />
        </LanguageProvider>
      </QueryClientProvider>,
    )

    expect(await screen.findByText("CPU (cores)")).toBeInTheDocument()
    expect(screen.getByText("Memory (MB)")).toBeInTheDocument()
    expect(screen.getByText("Network received (MB)")).toBeInTheDocument()
    expect(screen.getByText("Network sent (MB)")).toBeInTheDocument()
  })
})
