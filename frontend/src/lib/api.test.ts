import { describe, expect, it } from "vitest"
import { errorMessage, toApiError } from "./api"

describe("api error messages", () => {
  it("reads the detail of a problem document", () => {
    expect(
      errorMessage({
        type: "unavailable",
        title: "A dependency is unavailable",
        status: 503,
        detail: "the node agent is unreachable",
      }),
    ).toBe("the node agent is unreachable")
  })

  it("reads a message from an unexpected object instead of [object Object]", () => {
    expect(errorMessage({ message: "proxy refused the request" })).toBe(
      "proxy refused the request",
    )
    expect(errorMessage({ error: "upstream closed" })).toBe("upstream closed")
    expect(errorMessage({ code: 502 })).toBe("request failed")
    expect(errorMessage({ code: 502 })).not.toContain("[object Object]")
  })

  it("keeps the status of an unexpected object when the problem shape is invalid", () => {
    const error = toApiError({ status: "bad", detail: "upstream failed" })

    expect(error.status).toBe(0)
    expect(error.message).toBe("upstream failed")
  })
})
