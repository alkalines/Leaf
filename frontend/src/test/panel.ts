import { client } from "@/client/client.gen"

export type Handler = (request: Request) => Response | Promise<Response>

/// The panel's HTTP surface, as a test writes it.
///
/// The generated client reads `globalThis.fetch` on every request, so replacing
/// it here covers every screen without a mock of the client itself: the screens
/// run their real hooks and their real query functions.
export type Panel = {
  /// Answer one request. The handler returns the response the panel would.
  on: (route: string, handler: Handler) => void
  /// Every request seen, in order, which a test asserts on.
  readonly calls: Request[]
}

/// Replace `fetch` with a router over the routes a test declared.
///
/// A request whose path matches no declared route fails the test by name,
/// because a screen asking for something unexpected is a fact worth knowing.
export function installPanel(origin = "http://panel.test"): Panel {
  const routes = new Map<string, Handler>()
  const calls: Request[] = []

  const handler = async (
    input: RequestInfo | URL,
    init?: RequestInit,
  ): Promise<Response> => {
    const request =
      input instanceof Request
        ? input
        : new Request(new URL(String(input), origin), init)
    calls.push(request)

    const key = `${request.method} ${new URL(request.url).pathname}`
    const route = routes.get(key)

    if (route === undefined) {
      throw new Error(`no route declared for ${key}`)
    }

    return route(request)
  }

  globalThis.fetch = handler as typeof fetch

  // The generated client builds a `Request` from its configured URL, and Node
  // refuses a relative one, so the harness names the origin it answers on.
  client.setConfig({ baseUrl: origin })

  return {
    on(route, routeHandler) {
      routes.set(route, routeHandler)
    },
    calls,
  }
}

/// A JSON response, the way the panel writes one.
export function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  })
}

/// The problem document the panel writes for a failure.
export function problem(
  status: number,
  detail: string,
  extra: Record<string, unknown> = {},
): Response {
  return json(
    { type: "about:blank", title: detail, status, detail, ...extra },
    status,
  )
}
