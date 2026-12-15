import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import {
  createMemoryHistory,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router"
import { render } from "@testing-library/react"
import { routeTree } from "@/routeTree.gen"

/// Render the real application at `path`.
///
/// The route tree is the generated one, so a test drives the same guards,
/// loaders and screens the browser does; only the network is a test's.
export function renderApp(path: string) {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: {
        // A test that waits for a retry waits for nothing.
        retry: false,
        // A stale session would hide a guard that never ran.
        staleTime: 0,
      },
    },
  })

  const router = createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [path] }),
    context: { queryClient },
  })

  const result = render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  )

  return { ...result, queryClient, router }
}
