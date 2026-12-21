import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import {
  activeStatusTone,
  capabilityStateTone,
  configApplyTone,
  nodeHealthTone,
  observedLifecycleTone,
  StatusBadge,
} from "@/components/ui/badge"

describe("StatusBadge", () => {
  it("renders the label with the tone variant", () => {
    render(<StatusBadge tone={activeStatusTone(true)}>Enabled</StatusBadge>)

    expect(screen.getByText("Enabled")).toHaveAttribute(
      "data-variant",
      "default",
    )
  })

  it("uses the outline variant for an inactive state", () => {
    render(<StatusBadge tone={activeStatusTone(false)}>Disabled</StatusBadge>)

    expect(screen.getByText("Disabled")).toHaveAttribute(
      "data-variant",
      "outline",
    )
  })
})

describe("observed state tones", () => {
  it("maps node health to semantic tones", () => {
    expect(nodeHealthTone("healthy")).toBe("success")
    expect(nodeHealthTone("degraded")).toBe("warning")
    expect(nodeHealthTone("unhealthy")).toBe("destructive")
  })

  it("maps capability readiness to semantic tones", () => {
    expect(capabilityStateTone("ready")).toBe("success")
    expect(capabilityStateTone("unavailable")).toBe("warning")
    expect(capabilityStateTone("unsupported")).toBe("secondary")
  })

  it("maps configuration apply status to semantic tones", () => {
    expect(configApplyTone("applied")).toBe("success")
    expect(configApplyTone("pending")).toBe("info")
    expect(configApplyTone("degraded")).toBe("warning")
    expect(configApplyTone("restart_required")).toBe("warning")
    expect(configApplyTone("failed")).toBe("destructive")
  })

  it("maps observed instance lifecycles to semantic tones", () => {
    expect(observedLifecycleTone("running")).toBe("success")
    expect(observedLifecycleTone("creating")).toBe("warning")
    expect(observedLifecycleTone("failed")).toBe("destructive")
    expect(observedLifecycleTone("stopped")).toBe("secondary")
  })
})
