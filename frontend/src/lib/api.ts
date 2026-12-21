//! The panel's API surface: one configured client, the error shape, and the
//! query keys every screen shares.

import { z } from "zod"
import { client } from "@/client/client.gen"

/// Point the generated client at the panel.
///
/// The browser talks to the same origin the page was served from, and the Vite
/// dev server proxies `/api` to the backend, so no base URL is needed. The
/// session cookie must travel with every request, which is what `include` does.
client.setConfig({
  credentials: "include",
})

/// The problem document the backend writes, as much of it as a screen needs.
///
/// This is the boundary: the body arrives as JSON from the network, so it is
/// parsed once here and every screen reads a checked value.
const problemSchema = z.object({
  type: z.string().optional(),
  title: z.string().optional(),
  status: z.number().optional(),
  detail: z.string().optional(),
  errors: z.record(z.string(), z.array(z.string())).optional(),
})

type Problem = z.infer<typeof problemSchema>

/// A failure the API reported, carrying what a screen needs to explain it.
export class ApiError extends Error {
  readonly status: number
  readonly kind: string
  readonly fields: Record<string, string[]>

  constructor(status: number, problem: Problem) {
    super(problem.detail ?? problem.title ?? `request failed with ${status}`)
    this.name = "ApiError"
    this.status = status
    this.kind = problem.type ?? "unknown"
    this.fields = problem.errors ?? {}
  }

  /// Whether the failure is "you are not logged in", which sends the user to
  /// the login screen instead of showing an error.
  get isUnauthenticated(): boolean {
    return this.status === 401
  }

  /// The message to show for one form field, when the API named it.
  fieldError(field: string): string | undefined {
    return this.fields[field]?.[0]
  }
}

/// Read a human message from an arbitrary thrown value.
///
/// The generated client normally throws the parsed problem document, but a
/// transport or proxy failure can deliver another object shape. Never render
/// `String(object)` because that hides the real message behind `[object Object]`.
function describeError(error: unknown): string {
  if (error instanceof Error && error.message.trim() !== "") {
    return error.message.trim()
  }
  if (typeof error === "string" && error.trim() !== "") {
    return error.trim()
  }
  if (error !== null && typeof error === "object") {
    const record = error as Record<string, unknown>
    for (const key of ["detail", "message", "title", "error"]) {
      const value = record[key]
      if (typeof value === "string" && value.trim() !== "") {
        return value.trim()
      }
    }
  }

  return "request failed"
}

/// Turn whatever the generated client threw into an [`ApiError`].
///
/// With `throwOnError` the client throws the parsed body itself, not an `Error`
/// carrying the response, so the status has to come from the error interceptor
/// installed below. This function is the one place that knows both shapes;
/// everything above sees [`ApiError`].
export function toApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    return error
  }

  const parsed = problemSchema.safeParse(error)
  const detail = parsed.success
    ? parsed.data.detail?.trim() || parsed.data.title?.trim()
    : undefined

  return new ApiError(parsed.success ? (parsed.data.status ?? 0) : 0, {
    ...(parsed.success ? parsed.data : {}),
    detail: detail || describeError(error),
  })
}

/// The message a form shows for a failure, naming the field the API blamed.
export function errorMessage(error: unknown): string {
  const apiError = error instanceof ApiError ? error : toApiError(error)

  return apiError.message
}

// The client throws the response body, which carries the status the panel
// wrote, so a 401 stays a 401 after it leaves the transport.
client.interceptors.error.use((error, response) => {
  const parsed = problemSchema.safeParse(error)
  const detail = parsed.success
    ? parsed.data.detail?.trim() || parsed.data.title?.trim()
    : undefined

  return new ApiError(response?.status ?? 0, {
    ...(parsed.success ? parsed.data : {}),
    detail: detail || describeError(error),
  })
})

/// The query keys, in one place so a mutation invalidates exactly what a screen
/// reads.
export const keys = {
  me: ["me"] as const,
  users: ["users"] as const,
  nodes: ["nodes"] as const,
  placement: ["nodes", "placement"] as const,
  node: (id: string) => ["nodes", id] as const,
  allocations: (nodeId: string) => ["nodes", nodeId, "allocations"] as const,
  servers: ["servers"] as const,
  server: (id: string) => ["servers", id] as const,
  serverAllocations: (id: string) => ["servers", id, "allocations"] as const,
  powerActions: (id: string) => ["servers", id, "power-actions"] as const,
  resource: (name: string) => ["resource", name] as const,
}
